//! Loopback HTTP for the ACE Music service. No client crate: a socket and a parser.

use std::io::{self, ErrorKind, Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::time::Duration;

use serde_json::Value;

use crate::drive::{AceTransport, EventsPage, TransportError};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Origin {
    pub host: String,
    pub port: u16,
}

impl Origin {
    fn is_loopback(&self) -> bool {
        matches!(self.host.as_str(), "127.0.0.1" | "localhost" | "::1")
    }

    fn host_header(&self) -> String {
        if self.host == "::1" {
            format!("[::1]:{}", self.port)
        } else {
            format!("{}:{}", self.host, self.port)
        }
    }

    fn socket_addr(&self) -> io::Result<SocketAddr> {
        match self.host.as_str() {
            "127.0.0.1" | "localhost" => Ok(SocketAddr::from(([127, 0, 0, 1], self.port))),
            "::1" => Ok(SocketAddr::from((std::net::Ipv6Addr::LOCALHOST, self.port))),
            _ => Err(io::Error::new(ErrorKind::PermissionDenied, "not loopback")),
        }
    }
}

pub fn parse_loopback_origin(text: &str) -> Option<Origin> {
    for (prefix, host) in [
        ("http://127.0.0.1:", "127.0.0.1"),
        ("http://localhost:", "localhost"),
        ("http://[::1]:", "::1"),
    ] {
        let Some(index) = text.find(prefix) else {
            continue;
        };
        let rest = &text[index + prefix.len()..];
        let digits: String = rest.chars().take_while(|ch| ch.is_ascii_digit()).collect();
        let port: u16 = digits.parse().ok()?;
        if port == 0 {
            return None;
        }
        return Some(Origin {
            host: host.to_string(),
            port,
        });
    }
    None
}

pub struct HttpResponse {
    pub status: u16,
    pub body: Vec<u8>,
}

pub fn parse_http(raw: &[u8]) -> io::Result<Option<HttpResponse>> {
    let Some(split) = raw.windows(4).position(|window| window == b"\r\n\r\n") else {
        return Ok(None);
    };
    let header = std::str::from_utf8(&raw[..split])
        .map_err(|_| io::Error::new(ErrorKind::InvalidData, "headers"))?;
    let mut lines = header.split("\r\n");
    let status = lines
        .next()
        .and_then(|line| line.split_whitespace().nth(1))
        .and_then(|code| code.parse().ok())
        .ok_or_else(|| io::Error::new(ErrorKind::InvalidData, "status"))?;
    let mut length = None;
    for line in lines {
        let Some((name, value)) = line.split_once(':') else {
            continue;
        };
        if name.trim().eq_ignore_ascii_case("content-length") {
            length = value.trim().parse::<usize>().ok();
        }
        if name.trim().eq_ignore_ascii_case("transfer-encoding")
            && value.to_ascii_lowercase().contains("chunked")
        {
            return Err(io::Error::new(ErrorKind::InvalidData, "chunked"));
        }
    }
    let body_at = split + 4;
    let body = if let Some(length) = length {
        let end = body_at + length;
        if raw.len() < end {
            return Ok(None);
        }
        raw[body_at..end].to_vec()
    } else {
        raw[body_at..].to_vec()
    };
    Ok(Some(HttpResponse { status, body }))
}

pub fn http_exchange(
    origin: &Origin,
    method: &str,
    path: &str,
    body: Option<&[u8]>,
    timeout: Duration,
) -> io::Result<HttpResponse> {
    if !origin.is_loopback() {
        return Err(io::Error::new(ErrorKind::PermissionDenied, "not loopback"));
    }
    let mut stream = TcpStream::connect_timeout(&origin.socket_addr()?, timeout)?;
    stream.set_read_timeout(Some(timeout))?;
    stream.set_write_timeout(Some(timeout))?;
    let mut head = format!(
        "{method} {path} HTTP/1.1\r\nHost: {}\r\nConnection: close\r\nAccept: */*\r\n",
        origin.host_header()
    );
    if let Some(body) = body {
        head.push_str("Content-Type: application/json\r\n");
        head.push_str(&format!("Content-Length: {}\r\n", body.len()));
    }
    head.push_str("\r\n");
    stream.write_all(head.as_bytes())?;
    if let Some(body) = body {
        stream.write_all(body)?;
    }
    let mut raw = Vec::new();
    let mut buf = [0u8; 16 * 1024];
    loop {
        match stream.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => raw.extend_from_slice(&buf[..n]),
            Err(error)
                if error.kind() == ErrorKind::WouldBlock || error.kind() == ErrorKind::TimedOut =>
            {
                break;
            }
            Err(error) if error.kind() == ErrorKind::Interrupted => continue,
            Err(error) => return Err(error),
        }
        if response_complete(&raw) {
            if let Some(response) = parse_http(&raw)? {
                return Ok(response);
            }
        }
    }
    parse_http(&raw)?.ok_or_else(|| io::Error::new(ErrorKind::UnexpectedEof, "short http"))
}

fn response_complete(raw: &[u8]) -> bool {
    let Some(split) = raw.windows(4).position(|window| window == b"\r\n\r\n") else {
        return false;
    };
    let header = std::str::from_utf8(&raw[..split]).unwrap_or("");
    let length = header.lines().find_map(|line| {
        let (name, value) = line.split_once(':')?;
        if name.trim().eq_ignore_ascii_case("content-length") {
            value.trim().parse::<usize>().ok()
        } else {
            None
        }
    });
    match length {
        Some(length) => raw.len() >= split + 4 + length,
        None => false,
    }
}

pub fn identity_is_acemusic(origin: &Origin) -> bool {
    let Ok(response) = http_exchange(
        origin,
        "GET",
        "/api/identity",
        None,
        Duration::from_millis(500),
    ) else {
        return false;
    };
    if response.status != 200 {
        return false;
    }
    serde_json::from_slice::<Value>(&response.body)
        .ok()
        .and_then(|value| {
            value
                .get("service")
                .and_then(Value::as_str)
                .map(|s| s == "acemusic")
        })
        .unwrap_or(false)
}

pub fn service_is_ready(origin: &Origin) -> bool {
    let Ok(response) = http_exchange(origin, "GET", "/api/info", None, Duration::from_millis(500))
    else {
        return false;
    };
    if response.status != 200 {
        return false;
    }
    serde_json::from_slice::<Value>(&response.body)
        .ok()
        .and_then(|value| {
            value
                .get("readiness")
                .and_then(Value::as_str)
                .map(|state| state == "ready")
        })
        .unwrap_or(false)
}

pub struct HttpTransport {
    origin: Origin,
}

impl HttpTransport {
    pub fn new(origin: Origin) -> Self {
        Self { origin }
    }
}

impl AceTransport for HttpTransport {
    fn post_session(&mut self, body: &Value) -> Result<String, TransportError> {
        let bytes = serde_json::to_vec(body).map_err(|_| TransportError::Rejected)?;
        let response = http_exchange(
            &self.origin,
            "POST",
            "/api/sessions",
            Some(&bytes),
            Duration::from_secs(30),
        )
        .map_err(|_| TransportError::Offline)?;
        if !(200..300).contains(&response.status) {
            return Err(TransportError::Rejected);
        }
        let value: Value =
            serde_json::from_slice(&response.body).map_err(|_| TransportError::Rejected)?;
        let id = value
            .get("id")
            .and_then(Value::as_str)
            .ok_or(TransportError::Rejected)?;
        if id.is_empty() || !id.chars().all(|ch| ch.is_ascii_alphanumeric()) {
            return Err(TransportError::Rejected);
        }
        Ok(id.to_string())
    }

    fn get_events(&mut self, id: &str, since: u64) -> Result<EventsPage, TransportError> {
        let path = format!("/api/sessions/{id}/events?since={since}");
        let response = http_exchange(&self.origin, "GET", &path, None, Duration::from_secs(10))
            .map_err(|_| TransportError::Offline)?;
        if response.status != 200 {
            return Err(TransportError::Rejected);
        }
        let value: Value =
            serde_json::from_slice(&response.body).map_err(|_| TransportError::Rejected)?;
        let status = value
            .get("status")
            .and_then(Value::as_str)
            .unwrap_or("running")
            .to_string();
        let events = value
            .get("events")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        Ok(EventsPage { events, status })
    }

    fn get_pcm(&mut self, id: &str, start: u64, end: u64) -> Result<Vec<u8>, TransportError> {
        let path = format!("/api/sessions/{id}/pcm?start={start}&end={end}&mix=preview");
        let response = http_exchange(&self.origin, "GET", &path, None, Duration::from_secs(60))
            .map_err(|_| TransportError::Offline)?;
        if response.status != 200 {
            return Err(TransportError::Rejected);
        }
        Ok(response.body)
    }

    fn post_stop(&mut self, id: &str) -> Result<(), TransportError> {
        let path = format!("/api/sessions/{id}/stop");
        let response = http_exchange(
            &self.origin,
            "POST",
            &path,
            Some(b"{}"),
            Duration::from_secs(10),
        )
        .map_err(|_| TransportError::Offline)?;
        if !(200..300).contains(&response.status) {
            return Err(TransportError::Rejected);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_content_length_body_is_the_response_and_nothing_after_it() {
        let raw =
            b"HTTP/1.1 200 OK\r\nContent-Length: 11\r\nConnection: close\r\n\r\nhello worldEXTRA";
        let response = parse_http(raw).unwrap().unwrap();
        assert_eq!(response.status, 200);
        assert_eq!(response.body, b"hello world");
    }

    #[test]
    fn a_short_body_is_not_ready_yet() {
        let raw = b"HTTP/1.1 200 OK\r\nContent-Length: 4\r\n\r\nhi";
        assert!(parse_http(raw).unwrap().is_none());
    }

    #[test]
    fn only_a_loopback_origin_is_accepted() {
        assert_eq!(
            parse_loopback_origin("see http://127.0.0.1:8776/api"),
            Some(Origin {
                host: "127.0.0.1".into(),
                port: 8776
            })
        );
        assert!(parse_loopback_origin("http://example.com:23765").is_none());
        assert!(parse_loopback_origin("http://10.0.0.8:23765").is_none());
    }
}
