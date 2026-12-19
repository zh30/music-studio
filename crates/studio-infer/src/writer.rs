//! The lyric writer, run beside the music model.
//!
//! By default it is an MLX text model served by `mlx_lm server` from the same
//! Python environment acemusic installed. The server speaks the OpenAI chat
//! API, so `MUSIC_STUDIO_WRITER_URL` can point at any other loopback server
//! that does (Ollama, LM Studio) without changing anything else.
//!
//! The writer stays loaded across requests, like the music workers. It is
//! started on the first request, or earlier when the window asks it to warm up.

use std::fs;
use std::io::{self, BufRead, BufReader, ErrorKind, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Child, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant};

use serde_json::{json, Value};
use studio_core::{
    finish_for, needs_rewrite, parse_draft, pick_reference, with_reference, ChatMessage, Reference,
    WorkerEvent, WriterFail, WriterStatus,
};

use crate::http::{http_exchange, parse_loopback_origin, Origin};

/// The default until the candidates are measured on this machine; see
/// docs/research/lyric-writer-models.md. `MUSIC_STUDIO_WRITER_MODEL` overrides it.
pub const DEFAULT_MODEL: &str = "mlx-community/Qwen3.5-9B-4bit";

const PATTERNS: &[&str] = &[
    "*.json",
    "*.safetensors",
    "*.jinja",
    "*.txt",
    "*.model",
    "tokenizer*",
];
const MAX_TOKENS: u32 = 1_800;

#[derive(Clone, Debug)]
pub struct WriterEnv {
    /// A server the person runs themselves. Loopback only.
    pub url: Option<Origin>,
    pub model: String,
    pub python: Option<PathBuf>,
    /// `acemusic`, which lists the music model's built-in example prompts.
    pub acemusic: Option<PathBuf>,
}

impl WriterEnv {
    pub fn detect() -> Self {
        Self::for_hardware(crate::mac::MacHardware::detect())
    }

    pub(crate) fn for_hardware(hardware: crate::mac::MacHardware) -> Self {
        let url = std::env::var("MUSIC_STUDIO_WRITER_URL")
            .ok()
            .and_then(|text| parse_loopback_origin(&text));
        let default_model = if url.is_none() {
            hardware.writer_model(DEFAULT_MODEL)
        } else {
            DEFAULT_MODEL
        };
        Self {
            url,
            model: std::env::var("MUSIC_STUDIO_WRITER_MODEL")
                .ok()
                .filter(|model| !model.trim().is_empty())
                .unwrap_or_else(|| default_model.to_string()),
            python: std::env::var_os("MUSIC_STUDIO_PYTHON")
                .map(PathBuf::from)
                .filter(|path| path.is_file())
                .or_else(|| hardware.apple_silicon.then(find_mlx_python).flatten()),
            acemusic: crate::find_acemusic_bin(),
        }
    }
}

/// The 200 built-in example prompts (`acemusic examples --json`). They are the
/// prompts the model was evaluated on, so they are the style to write in.
fn load_examples(acemusic: Option<&Path>) -> Vec<Reference> {
    let Some(bin) = acemusic else {
        return Vec::new();
    };
    let Ok(output) = crate::mac::native_command(bin)
        .args(["examples", "--json", "--quiet"])
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
    else {
        return Vec::new();
    };
    serde_json::from_slice::<Vec<Reference>>(&output.stdout).unwrap_or_default()
}

pub struct Writer {
    env: WriterEnv,
    examples: Option<Vec<Reference>>,
    server: Option<(Child, Origin)>,
    /// What the server was given as `--model`: the local snapshot path.
    model_ref: String,
}

impl Writer {
    pub fn new(env: WriterEnv) -> Self {
        let model_ref = env.model.clone();
        Self {
            env,
            examples: None,
            server: None,
            model_ref,
        }
    }

    pub(crate) fn unload_owned_server(&mut self) {
        if let Some((mut child, _)) = self.server.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }

    /// Download, start, and load the model as needed. Status goes out as events.
    pub fn ensure_ready(
        &mut self,
        cancel: &AtomicBool,
        emit: &mut dyn FnMut(WorkerEvent),
    ) -> Result<Origin, WriterFail> {
        if let Some(origin) = self.env.url.clone() {
            return Ok(origin);
        }
        if let Some((child, origin)) = self.server.as_mut() {
            if matches!(child.try_wait(), Ok(None)) && health(origin) {
                return Ok(origin.clone());
            }
            let _ = child.kill();
            let _ = child.wait();
            self.server = None;
        }
        let python = self.env.python.clone().ok_or(WriterFail::Unavailable)?;
        let path = download(&python, &self.env.model, cancel, emit)?;
        emit(WorkerEvent::Writer {
            status: WriterStatus::Loading,
        });
        let port = free_port().map_err(|_| WriterFail::Runtime)?;
        let origin = Origin {
            host: "127.0.0.1".into(),
            port,
        };
        let mut child = crate::mac::native_command(&python)
            .args(["-m", "mlx_lm", "server", "--model"])
            .arg(&path)
            .args(["--host", "127.0.0.1", "--port", &port.to_string()])
            .args(["--max-tokens", &MAX_TOKENS.to_string()])
            .args(["--chat-template-args", r#"{"enable_thinking":false}"#])
            .args(["--log-level", "WARNING"])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::inherit())
            .spawn()
            .map_err(|_| WriterFail::Runtime)?;
        let started = Instant::now();
        loop {
            if cancel.load(Ordering::Relaxed) {
                let _ = child.kill();
                let _ = child.wait();
                return Err(WriterFail::Runtime);
            }
            if health(&origin) {
                break;
            }
            match child.try_wait() {
                Ok(None) if started.elapsed() < Duration::from_secs(180) => {
                    thread::sleep(Duration::from_millis(250));
                }
                _ => {
                    let _ = child.kill();
                    let _ = child.wait();
                    return Err(WriterFail::Runtime);
                }
            }
        }
        self.model_ref = path.display().to_string();
        self.server = Some((child, origin.clone()));
        // The server loads weights on its first request. Pay that here, not in the person's first draft.
        let warm = vec![ChatMessage {
            role: "user".into(),
            content: "Hi".into(),
        }];
        let _ = stream_chat(&origin, &self.model_ref, &warm, 1, cancel, &mut |_| {});
        emit(WorkerEvent::Writer {
            status: WriterStatus::Ready,
        });
        Ok(origin)
    }

    /// One draft. `Drafting` carries the text so far; the end is `Drafted` or `DraftFailed`.
    pub fn write(
        &mut self,
        messages: &[ChatMessage],
        cancel: &AtomicBool,
        emit: &mut dyn FnMut(WorkerEvent),
    ) {
        let mut messages = messages.to_vec();
        let examples = self
            .examples
            .get_or_insert_with(|| load_examples(self.env.acemusic.as_deref()));
        let request = messages
            .iter()
            .rev()
            .find(|message| message.role == "user")
            .map(|message| message.content.clone())
            .unwrap_or_default();
        if let Some(reference) = pick_reference(examples, &request) {
            with_reference(&mut messages, reference);
        }
        // The framing line the core added is for the writer; intent is read from the person's words.
        let request = request.split("\n\n(").next().unwrap_or(&request).to_string();
        let messages = messages.as_slice();
        let origin = match self.ensure_ready(cancel, emit) {
            Ok(origin) => origin,
            Err(reason) => {
                if !cancel.load(Ordering::Relaxed) {
                    emit(WorkerEvent::DraftFailed { reason });
                }
                return;
            }
        };
        let model = if self.env.url.is_some() {
            self.env.model.clone()
        } else {
            self.model_ref.clone()
        };
        let Some(mut text) = self.stream_draft(&origin, &model, messages, cancel, emit) else {
            return;
        };
        let Some(draft) = finish_for(&request, parse_draft(&text)) else {
            emit(WorkerEvent::DraftFailed {
                reason: WriterFail::Empty,
            });
            return;
        };
        // Lyrics in the wrong language cannot be fixed by cleaning. One rewrite, with the reason.
        if let Some(fix) = needs_rewrite(&request, &draft) {
            let mut again = messages.to_vec();
            again.push(ChatMessage {
                role: "assistant".into(),
                content: text.clone(),
            });
            again.push(ChatMessage {
                role: "user".into(),
                content: fix,
            });
            if let Some(second) = self.stream_draft(&origin, &model, &again, cancel, emit) {
                if finish_for(&request, parse_draft(&second)).is_some() {
                    text = second;
                }
            } else if cancel.load(Ordering::Relaxed) {
                return;
            }
        }
        emit(WorkerEvent::Drafted { text });
    }

    /// Stream one answer, sending the text so far as it grows. `None` means
    /// cancelled, or failed with the failure already reported.
    fn stream_draft(
        &mut self,
        origin: &Origin,
        model: &str,
        messages: &[ChatMessage],
        cancel: &AtomicBool,
        emit: &mut dyn FnMut(WorkerEvent),
    ) -> Option<String> {
        let mut text = String::new();
        let mut last = Instant::now();
        let result = stream_chat(origin, model, messages, MAX_TOKENS, cancel, &mut |piece| {
            text.push_str(piece);
            if last.elapsed() >= Duration::from_millis(60) {
                last = Instant::now();
                emit(WorkerEvent::Drafting { text: text.clone() });
            }
        });
        if cancel.load(Ordering::Relaxed) {
            return None;
        }
        if result.is_err() && text.is_empty() {
            // A server that died mid-session is restarted on the next request.
            self.unload_owned_server();
            emit(WorkerEvent::DraftFailed {
                reason: WriterFail::Runtime,
            });
            return None;
        }
        Some(text)
    }
}

impl Drop for Writer {
    fn drop(&mut self) {
        self.unload_owned_server();
    }
}

/// The newest acemusic runtime that has mlx-lm. That environment already has MLX
/// for this machine, so the writer needs no second Python install.
fn find_mlx_python() -> Option<PathBuf> {
    let home = std::env::var_os("HOME").map(PathBuf::from)?;
    let runtime = home.join("Library/Application Support/acemusic/runtime");
    let mut found: Vec<(std::time::SystemTime, PathBuf)> = fs::read_dir(runtime)
        .ok()?
        .filter_map(Result::ok)
        .filter_map(|entry| {
            let venv = entry.path().join("venv");
            let python = venv.join("bin/python");
            let has_mlx_lm = fs::read_dir(venv.join("lib"))
                .ok()?
                .filter_map(Result::ok)
                .any(|dir| dir.path().join("site-packages/mlx_lm/server.py").is_file());
            if !python.is_file() || !has_mlx_lm {
                return None;
            }
            let modified = entry.metadata().and_then(|meta| meta.modified()).ok()?;
            Some((modified, python))
        })
        .collect();
    found.sort();
    found.pop().map(|(_, python)| python)
}

const DOWNLOAD_PY: &str = r#"
import fnmatch, json, os, sys
from huggingface_hub import HfApi, snapshot_download
repo, patterns = sys.argv[1], json.loads(sys.argv[2])
def complete(path):
    index = os.path.join(path, "model.safetensors.index.json")
    if os.path.isfile(index):
        files = set(json.load(open(index))["weight_map"].values())
    else:
        files = {"model.safetensors"}
    return all(os.path.isfile(os.path.join(path, name)) for name in files) and os.path.isfile(os.path.join(path, "config.json"))
try:
    path = snapshot_download(repo, allow_patterns=patterns, local_files_only=True)
    if complete(path):
        print(json.dumps({"path": path}), flush=True)
        sys.exit(0)
except Exception:
    pass
info = HfApi().model_info(repo, files_metadata=True)
total = sum((s.size or 0) for s in info.siblings if any(fnmatch.fnmatch(s.rfilename, p) for p in patterns))
print(json.dumps({"total": total}), flush=True)
path = snapshot_download(repo, allow_patterns=patterns)
print(json.dumps({"path": path}), flush=True)
"#;

/// The model's local snapshot. While files arrive, the bytes on disk are reported.
fn download(
    python: &Path,
    repo: &str,
    cancel: &AtomicBool,
    emit: &mut dyn FnMut(WorkerEvent),
) -> Result<PathBuf, WriterFail> {
    let mut child = crate::mac::native_command(python)
        .args(["-c", DOWNLOAD_PY, repo])
        .arg(serde_json::to_string(PATTERNS).unwrap_or_default())
        .env("HF_HUB_DISABLE_PROGRESS_BARS", "1")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|_| WriterFail::Download)?;
    let stdout = child.stdout.take().ok_or(WriterFail::Download)?;
    let (tx, rx) = mpsc::channel::<Value>();
    thread::spawn(move || {
        for line in BufReader::new(stdout).lines().map_while(Result::ok) {
            if let Ok(value) = serde_json::from_str::<Value>(&line) {
                let _ = tx.send(value);
            }
        }
    });
    let cache = repo_cache_dir(repo);
    let mut total = 0u64;
    let mut path = None;
    loop {
        if cancel.load(Ordering::Relaxed) {
            let _ = child.kill();
            let _ = child.wait();
            return Err(WriterFail::Download);
        }
        while let Ok(value) = rx.try_recv() {
            if let Some(bytes) = value.get("total").and_then(Value::as_u64) {
                total = bytes;
            }
            if let Some(found) = value.get("path").and_then(Value::as_str) {
                path = Some(PathBuf::from(found));
            }
        }
        if let Some(path) = path.take() {
            let _ = child.wait();
            return Ok(path);
        }
        if let Ok(Some(_)) = child.try_wait() {
            // The process may have printed its path just before exiting.
            thread::sleep(Duration::from_millis(50));
            while let Ok(value) = rx.try_recv() {
                if let Some(found) = value.get("path").and_then(Value::as_str) {
                    return Ok(PathBuf::from(found));
                }
            }
            return Err(WriterFail::Download);
        }
        if total > 0 {
            emit(WorkerEvent::Writer {
                status: WriterStatus::Downloading {
                    present_bytes: dir_bytes(&cache).min(total),
                    total_bytes: total,
                },
            });
        }
        thread::sleep(Duration::from_millis(500));
    }
}

fn repo_cache_dir(repo: &str) -> PathBuf {
    let hub = std::env::var_os("HF_HUB_CACHE")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HF_HOME").map(|home| PathBuf::from(home).join("hub")))
        .or_else(|| {
            std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".cache/huggingface/hub"))
        })
        .unwrap_or_else(|| PathBuf::from("."));
    hub.join(format!("models--{}", repo.replace('/', "--")))
}

fn dir_bytes(dir: &Path) -> u64 {
    let Ok(entries) = fs::read_dir(dir) else {
        return 0;
    };
    entries
        .filter_map(Result::ok)
        .map(|entry| match entry.file_type() {
            Ok(kind) if kind.is_dir() => dir_bytes(&entry.path()),
            Ok(kind) if kind.is_file() => entry.metadata().map(|meta| meta.len()).unwrap_or(0),
            _ => 0,
        })
        .sum()
}

fn free_port() -> io::Result<u16> {
    let listener = TcpListener::bind("127.0.0.1:0")?;
    Ok(listener.local_addr()?.port())
}

fn health(origin: &Origin) -> bool {
    http_exchange(origin, "GET", "/health", None, Duration::from_millis(500))
        .map(|response| response.status == 200)
        .unwrap_or(false)
}

/// POST a streaming chat completion and hand each text delta to `on_text`.
/// Reasoning deltas are not the answer and are dropped.
fn stream_chat(
    origin: &Origin,
    model: &str,
    messages: &[ChatMessage],
    max_tokens: u32,
    cancel: &AtomicBool,
    on_text: &mut dyn FnMut(&str),
) -> io::Result<()> {
    let body = json!({
        "model": model,
        "messages": messages,
        "stream": true,
        "max_tokens": max_tokens,
        "temperature": 0.8,
        "top_p": 0.95,
        "chat_template_kwargs": {"enable_thinking": false},
    });
    let body = serde_json::to_vec(&body)?;
    let addr = std::net::SocketAddr::from(([127, 0, 0, 1], origin.port));
    if !matches!(origin.host.as_str(), "127.0.0.1" | "localhost") {
        return Err(io::Error::new(ErrorKind::PermissionDenied, "not loopback"));
    }
    let mut stream = TcpStream::connect_timeout(&addr, Duration::from_secs(2))?;
    stream.set_read_timeout(Some(Duration::from_millis(250)))?;
    let head = format!(
        "POST /v1/chat/completions HTTP/1.1\r\nHost: {}:{}\r\nConnection: close\r\nAccept: text/event-stream\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n",
        origin.host,
        origin.port,
        body.len()
    );
    stream.write_all(head.as_bytes())?;
    stream.write_all(&body)?;
    let mut reader = SseReader::default();
    let mut buf = [0u8; 8 * 1024];
    let mut idle = Instant::now();
    loop {
        if cancel.load(Ordering::Relaxed) {
            return Ok(());
        }
        match stream.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => {
                idle = Instant::now();
                for event in reader.push(&buf[..n])? {
                    if event == "[DONE]" {
                        return Ok(());
                    }
                    if let Some(text) = delta_text(&event) {
                        on_text(&text);
                    }
                }
            }
            Err(error)
                if matches!(error.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut) =>
            {
                // A loading model can be quiet for a while. Two minutes of nothing is a stall.
                if idle.elapsed() > Duration::from_secs(120) {
                    return Err(error);
                }
            }
            Err(error) if error.kind() == ErrorKind::Interrupted => {}
            Err(error) => return Err(error),
        }
    }
    if reader.status.is_some_and(|status| !(200..300).contains(&status)) {
        return Err(io::Error::other("writer rejected the request"));
    }
    Ok(())
}

fn delta_text(event: &str) -> Option<String> {
    let value: Value = serde_json::from_str(event).ok()?;
    let choice = value.get("choices")?.get(0)?;
    let delta = choice.get("delta").or_else(|| choice.get("message"))?;
    delta
        .get("content")
        .and_then(Value::as_str)
        .filter(|text| !text.is_empty())
        .map(str::to_string)
}

/// Server-sent events over a raw socket: the status line and headers, then a
/// body that may be chunked (Ollama) or plain until close (mlx-lm).
#[derive(Default)]
struct SseReader {
    head: Vec<u8>,
    status: Option<u16>,
    chunked: bool,
    /// Undecoded chunked bytes.
    pending: Vec<u8>,
    /// Decoded body text not yet split into events.
    body: String,
    /// Bytes of an unfinished UTF-8 character.
    utf8: Vec<u8>,
}

impl SseReader {
    fn push(&mut self, bytes: &[u8]) -> io::Result<Vec<String>> {
        let mut decoded = Vec::new();
        if self.status.is_none() {
            self.head.extend_from_slice(bytes);
            let Some(split) = self.head.windows(4).position(|w| w == b"\r\n\r\n") else {
                return Ok(Vec::new());
            };
            let header = String::from_utf8_lossy(&self.head[..split]).to_string();
            self.status = header
                .lines()
                .next()
                .and_then(|line| line.split_whitespace().nth(1))
                .and_then(|code| code.parse().ok());
            self.chunked = header.lines().any(|line| {
                let lower = line.to_ascii_lowercase();
                lower.starts_with("transfer-encoding:") && lower.contains("chunked")
            });
            let rest = self.head[split + 4..].to_vec();
            self.head.clear();
            self.feed(&rest, &mut decoded);
        } else {
            self.feed(bytes, &mut decoded);
        }
        self.utf8.extend_from_slice(&decoded);
        let valid = match std::str::from_utf8(&self.utf8) {
            Ok(text) => text.len(),
            Err(error) => error.valid_up_to(),
        };
        let text = String::from_utf8_lossy(&self.utf8[..valid]).to_string();
        self.utf8.drain(..valid);
        self.body.push_str(&text);
        let mut events = Vec::new();
        while let Some(end) = self.body.find("\n\n") {
            let block: String = self.body.drain(..end + 2).collect();
            let data: Vec<&str> = block
                .lines()
                .filter_map(|line| line.strip_prefix("data:"))
                .map(str::trim_start)
                .collect();
            if !data.is_empty() {
                events.push(data.join("\n"));
            }
        }
        Ok(events)
    }

    fn feed(&mut self, bytes: &[u8], out: &mut Vec<u8>) {
        if !self.chunked {
            out.extend_from_slice(bytes);
            return;
        }
        self.pending.extend_from_slice(bytes);
        loop {
            let Some(line_end) = self.pending.windows(2).position(|w| w == b"\r\n") else {
                return;
            };
            let size_text = String::from_utf8_lossy(&self.pending[..line_end]).to_string();
            let Ok(size) = usize::from_str_radix(size_text.split(';').next().unwrap_or("").trim(), 16)
            else {
                self.pending.clear();
                return;
            };
            let start = line_end + 2;
            if self.pending.len() < start + size + 2 {
                return;
            }
            out.extend_from_slice(&self.pending[start..start + size]);
            self.pending.drain(..start + size + 2);
            if size == 0 {
                return;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plain_event_stream_splits_into_data_events_across_reads() {
        let mut reader = SseReader::default();
        let first = reader
            .push(b"HTTP/1.0 200 OK\r\nContent-type: text/event-stream\r\n\r\ndata: {\"a\":1}\n\ndata: {\"b\"")
            .unwrap();
        assert_eq!(first, vec!["{\"a\":1}".to_string()]);
        let second = reader.push(b":2}\n\ndata: [DONE]\n\n").unwrap();
        assert_eq!(second, vec!["{\"b\":2}".to_string(), "[DONE]".to_string()]);
        assert_eq!(reader.status, Some(200));
    }

    #[test]
    fn chunked_bodies_and_split_characters_decode() {
        let mut reader = SseReader::default();
        let event = "data: {\"t\":\"歌\"}\n\n".as_bytes();
        let (a, b) = event.split_at(13); // inside the three bytes of 歌
        let mut raw = b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n".to_vec();
        raw.extend_from_slice(format!("{:x}\r\n", a.len()).as_bytes());
        raw.extend_from_slice(a);
        raw.extend_from_slice(b"\r\n");
        let first = reader.push(&raw).unwrap();
        assert!(first.is_empty());
        let mut rest = format!("{:x}\r\n", b.len()).into_bytes();
        rest.extend_from_slice(b);
        rest.extend_from_slice(b"\r\n0\r\n\r\n");
        let second = reader.push(&rest).unwrap();
        assert_eq!(second, vec!["{\"t\":\"歌\"}".to_string()]);
    }

    #[test]
    fn delta_text_reads_content_and_skips_reasoning() {
        assert_eq!(
            delta_text(r#"{"choices":[{"delta":{"content":"La"}}]}"#),
            Some("La".to_string())
        );
        assert_eq!(
            delta_text(r#"{"choices":[{"delta":{"reasoning":"hmm"}}]}"#),
            None
        );
    }

    #[test]
    fn the_cache_directory_follows_the_hub_layout() {
        let dir = repo_cache_dir("mlx-community/Qwen3.5-9B-4bit");
        assert!(dir.ends_with("models--mlx-community--Qwen3.5-9B-4bit"));
    }
}
