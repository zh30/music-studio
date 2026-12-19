//! One song against an ACE Music service. PCM lands in the ring; progress is events.

use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;
use std::time::Duration;

use serde_json::Value;
use studio_core::{FailReason, PcmRing, SongRequest, WorkerEvent, SAMPLE_RATE_HZ};

const MAX_PCM_FRAMES: u64 = 1_536_000;
/// ACE Music returns at most this many events per `/events` page, and it can
/// already say `complete` on a full page. The audio often starts on the next page.
const EVENT_PAGE_CAP: usize = 256;

pub enum TransportError {
    Offline,
    Rejected,
}

pub struct EventsPage {
    pub events: Vec<Value>,
    pub status: String,
}

pub trait AceTransport {
    fn post_session(&mut self, body: &Value) -> Result<String, TransportError>;
    fn get_events(&mut self, id: &str, since: u64) -> Result<EventsPage, TransportError>;
    fn get_pcm(&mut self, id: &str, start: u64, end: u64) -> Result<Vec<u8>, TransportError>;
    fn post_stop(&mut self, id: &str) -> Result<(), TransportError>;
}

pub enum DriveEnd {
    Done { seconds: f64 },
    Stopped,
    Failed(FailReason),
}

pub fn session_body(request: &SongRequest) -> Value {
    let mut body = serde_json::json!({
        "caption": request.caption,
        "lyrics": request.lyrics,
        "abc": request.write_score,
    });
    if let Some(duration) = request.duration_seconds {
        body["duration"] = duration.into();
    }
    if let Some(bpm) = request.bpm {
        body["bpm"] = bpm.into();
    }
    if let Some(key) = &request.key {
        body["keyscale"] = key.clone().into();
    }
    if let Some(metre) = request.metre {
        body["timesignature"] = metre.into();
    }
    if let Some(seed) = request.seed {
        body["seed"] = seed.into();
    }
    if let Some(score) = &request.score {
        body["score"] = score.clone().into();
    }
    body
}

pub fn drive<T: AceTransport>(
    request: &SongRequest,
    ring: &PcmRing,
    transport: &mut T,
    cancel: &AtomicBool,
    mut emit: impl FnMut(WorkerEvent),
) -> DriveEnd {
    if cancel.load(Ordering::Relaxed) {
        return DriveEnd::Stopped;
    }
    ring.begin_song();
    let id = match transport.post_session(&session_body(request)) {
        Ok(id) => id,
        Err(TransportError::Offline) => return DriveEnd::Failed(FailReason::Runtime),
        Err(TransportError::Rejected) => return DriveEnd::Failed(FailReason::Other),
    };
    let mut since = 0u64;
    let mut fetched_until = 0u64;
    let mut last_samples = None;
    loop {
        if cancel.load(Ordering::Relaxed) {
            let _ = transport.post_stop(&id);
            return DriveEnd::Stopped;
        }
        let page = match transport.get_events(&id, since) {
            Ok(page) => page,
            Err(TransportError::Offline) => return DriveEnd::Failed(FailReason::Runtime),
            Err(TransportError::Rejected) => return DriveEnd::Failed(FailReason::Other),
        };
        let page_since = since;
        for event in &page.events {
            if let Some(seq) = as_u64(event.get("seq")) {
                if seq > since {
                    since = seq;
                }
            }
            match event.get("event").and_then(Value::as_str) {
                Some("metadata") => {
                    if let Some(plan) = plan_from(event) {
                        emit(plan);
                    }
                }
                Some("abc" | "abc_final") => {
                    if let Some(text) = event.get("text").and_then(Value::as_str) {
                        emit(WorkerEvent::Score {
                            abc: text.to_string(),
                        });
                    }
                }
                Some("audio") => {
                    let Some(start) = as_u64(event.get("start")) else {
                        continue;
                    };
                    let Some(end) = as_u64(event.get("end")) else {
                        continue;
                    };
                    match pull_pcm(
                        transport,
                        ring,
                        &id,
                        start,
                        end,
                        fetched_until,
                        cancel,
                        &mut emit,
                    ) {
                        Ok(next) => fetched_until = next,
                        Err(end) => return end,
                    }
                }
                Some("status") => {
                    if let Some(samples) = as_u64(event.get("samples")) {
                        last_samples = Some(samples);
                    }
                }
                _ => {}
            }
        }
        // A full page is not the end, even when the status is already terminal.
        if page.events.len() >= EVENT_PAGE_CAP && since > page_since {
            continue;
        }
        match page.status.as_str() {
            "complete" => {
                let frames = last_samples.unwrap_or(fetched_until);
                return DriveEnd::Done {
                    seconds: frames as f64 / f64::from(SAMPLE_RATE_HZ),
                };
            }
            "stopped" | "paused" => return DriveEnd::Stopped,
            "failed" => return DriveEnd::Failed(FailReason::Other),
            _ => thread::sleep(Duration::from_millis(200)),
        }
    }
}

fn pull_pcm<T: AceTransport>(
    transport: &mut T,
    ring: &PcmRing,
    id: &str,
    start: u64,
    end: u64,
    fetched_until: u64,
    cancel: &AtomicBool,
    emit: &mut impl FnMut(WorkerEvent),
) -> Result<u64, DriveEnd> {
    if end < start {
        return Err(DriveEnd::Failed(FailReason::Other));
    }
    let mut cursor = if fetched_until == 0 {
        start
    } else {
        start.min(fetched_until)
    };
    let mut published = fetched_until;
    while cursor < end {
        if cancel.load(Ordering::Relaxed) {
            let _ = transport.post_stop(id);
            return Err(DriveEnd::Stopped);
        }
        let chunk_end = end.min(cursor + MAX_PCM_FRAMES);
        let bytes = match transport.get_pcm(id, cursor, chunk_end) {
            Ok(bytes) => bytes,
            Err(TransportError::Offline) => return Err(DriveEnd::Failed(FailReason::Runtime)),
            Err(TransportError::Rejected) => return Err(DriveEnd::Failed(FailReason::Other)),
        };
        let Some(mut samples) = samples_from(&bytes) else {
            return Err(DriveEnd::Failed(FailReason::Other));
        };
        let requested = ((chunk_end - cursor) * 2) as usize;
        if samples.len() > requested {
            samples.truncate(requested);
        }
        if samples.is_empty() {
            return Err(DriveEnd::Failed(FailReason::Other));
        }
        let wrote = match ring.write_frames(cursor, &samples) {
            Ok(commit) => commit,
            Err(_) => return Err(DriveEnd::Failed(FailReason::Other)),
        };
        let frames = (samples.len() / 2) as u64;
        cursor += frames;
        published = published.max(wrote);
        emit(WorkerEvent::Window {
            committed_sample_frames: published,
        });
    }
    Ok(published.max(end))
}

fn plan_from(event: &Value) -> Option<WorkerEvent> {
    let meta = event.get("metadata")?;
    let bpm = number_u32(meta.get("bpm"))?;
    let key = meta.get("keyscale")?.as_str()?.to_string();
    let metre = u8::try_from(number_u32(meta.get("timesignature"))?).ok()?;
    let duration_seconds = number_u32(meta.get("duration"))?;
    let language = meta
        .get("language")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    Some(WorkerEvent::Plan {
        bpm,
        key,
        metre,
        duration_seconds,
        language,
    })
}

fn number_u32(value: Option<&Value>) -> Option<u32> {
    let value = value?;
    if let Some(number) = value.as_u64() {
        return u32::try_from(number).ok();
    }
    if let Some(number) = value.as_f64() {
        if number.is_finite() && (0.0..u32::MAX as f64).contains(&number) {
            return Some(number.round() as u32);
        }
    }
    value.as_str()?.trim().parse().ok()
}

fn as_u64(value: Option<&Value>) -> Option<u64> {
    let value = value?;
    if let Some(number) = value.as_u64() {
        return Some(number);
    }
    let number = value.as_f64()?;
    if number.is_finite() && number >= 0.0 {
        Some(number.round() as u64)
    } else {
        None
    }
}

fn samples_from(bytes: &[u8]) -> Option<Vec<f32>> {
    if !bytes.len().is_multiple_of(8) {
        return None;
    }
    Some(
        bytes
            .chunks_exact(4)
            .map(|chunk| f32::from_le_bytes(chunk.try_into().unwrap()))
            .collect(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;
    use studio_core::prepare;

    struct Scripted {
        pcm: Vec<u8>,
        pcm_calls: u32,
    }

    impl AceTransport for Scripted {
        fn post_session(&mut self, body: &Value) -> Result<String, TransportError> {
            assert_eq!(body["caption"], "quiet piano");
            assert_eq!(body["lyrics"], "");
            assert_eq!(body["abc"], true);
            Ok("song".into())
        }

        fn get_events(&mut self, id: &str, since: u64) -> Result<EventsPage, TransportError> {
            assert_eq!(id, "song");
            if since >= 23 {
                return Ok(EventsPage {
                    events: Vec::new(),
                    status: "complete".into(),
                });
            }
            Ok(EventsPage {
                status: "complete".into(),
                events: vec![
                    serde_json::json!({
                        "seq": 10,
                        "event": "metadata",
                        "metadata": {
                            "bpm": 90.0,
                            "keyscale": "C major",
                            "timesignature": 4,
                            "duration": 30,
                            "language": "en"
                        }
                    }),
                    serde_json::json!({
                        "seq": 23,
                        "event": "audio",
                        "start": 0,
                        "end": 2,
                        "sample_rate": 48000
                    }),
                ],
            })
        }

        fn get_pcm(&mut self, id: &str, start: u64, end: u64) -> Result<Vec<u8>, TransportError> {
            assert_eq!(id, "song");
            assert_eq!((start, end), (0, 2));
            self.pcm_calls += 1;
            Ok(self.pcm.clone())
        }

        fn post_stop(&mut self, _id: &str) -> Result<(), TransportError> {
            Ok(())
        }
    }

    #[test]
    fn a_scripted_service_writes_the_window_into_the_ring() {
        let path =
            std::env::temp_dir().join(format!("music-studio-drive-{}.pcm", std::process::id()));
        let ring = PcmRing::create(&path, 8).unwrap();
        let request = prepare("quiet piano", "", None).unwrap();
        let mut samples = Vec::new();
        samples.extend(0.25_f32.to_le_bytes());
        samples.extend((-0.5_f32).to_le_bytes());
        samples.extend(0.125_f32.to_le_bytes());
        samples.extend(0.75_f32.to_le_bytes());
        let mut transport = Scripted {
            pcm: samples,
            pcm_calls: 0,
        };
        let mut progress = Vec::new();
        let end = drive(
            &request,
            &ring,
            &mut transport,
            &AtomicBool::new(false),
            |event| progress.push(event),
        );
        assert!(
            matches!(end, DriveEnd::Done { seconds } if (seconds - 2.0 / 48000.0).abs() < 1e-9)
        );
        assert_eq!(transport.pcm_calls, 1);
        assert!(progress.iter().any(|event| matches!(
            event,
            WorkerEvent::Plan {
                bpm: 90,
                metre: 4,
                ..
            }
        )));
        assert_eq!(ring.commit(), 2);
        assert_eq!(ring.read_frame(0), Some((0.25, -0.5)));
        assert_eq!(ring.read_frame(1), Some((0.125, 0.75)));
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn cancel_before_audio_publishes_nothing() {
        let path =
            std::env::temp_dir().join(format!("music-studio-cancel-{}.pcm", std::process::id()));
        let ring = PcmRing::create(&path, 4).unwrap();
        let request = prepare("quiet piano", "", None).unwrap();
        let cancel = Arc::new(AtomicBool::new(false));
        struct StopNow {
            cancel: Arc<AtomicBool>,
        }
        impl AceTransport for StopNow {
            fn post_session(&mut self, _body: &Value) -> Result<String, TransportError> {
                self.cancel.store(true, Ordering::Relaxed);
                Ok("song".into())
            }
            fn get_events(&mut self, _: &str, _: u64) -> Result<EventsPage, TransportError> {
                panic!("events after cancel");
            }
            fn get_pcm(&mut self, _: &str, _: u64, _: u64) -> Result<Vec<u8>, TransportError> {
                panic!("pcm after cancel");
            }
            fn post_stop(&mut self, id: &str) -> Result<(), TransportError> {
                assert_eq!(id, "song");
                Ok(())
            }
        }
        let end = drive(
            &request,
            &ring,
            &mut StopNow {
                cancel: Arc::clone(&cancel),
            },
            &cancel,
            |_| {},
        );
        assert!(matches!(end, DriveEnd::Stopped));
        assert_eq!(ring.commit(), 0);
        assert_eq!(ring.read_frame(0), None);
        let _ = std::fs::remove_file(&path);
    }

    /// The service marks the first 256-event page complete and puts the audio later.
    #[test]
    fn a_full_page_marked_complete_still_reads_the_audio_on_the_next_page() {
        let path = std::env::temp_dir().join(format!(
            "music-studio-page-{}.pcm",
            std::process::id()
        ));
        let ring = PcmRing::create(&path, 8).unwrap();
        let request = prepare("quiet piano", "", None).unwrap();
        let mut pcm = Vec::new();
        pcm.extend(0.5_f32.to_le_bytes());
        pcm.extend((-0.25_f32).to_le_bytes());
        struct Paged {
            pcm: Vec<u8>,
            requests: Vec<u64>,
            pcm_calls: u32,
        }
        impl AceTransport for Paged {
            fn post_session(&mut self, body: &Value) -> Result<String, TransportError> {
                assert_eq!(body["caption"], "quiet piano");
                Ok("paged".into())
            }
            fn get_events(&mut self, id: &str, since: u64) -> Result<EventsPage, TransportError> {
                assert_eq!(id, "paged");
                self.requests.push(since);
                if since == 0 {
                    let events = (1..=super::EVENT_PAGE_CAP)
                        .map(|seq| serde_json::json!({"seq": seq, "event": "token"}))
                        .collect();
                    return Ok(EventsPage {
                        events,
                        status: "complete".into(),
                    });
                }
                assert_eq!(since, super::EVENT_PAGE_CAP as u64);
                Ok(EventsPage {
                    status: "complete".into(),
                    events: vec![serde_json::json!({
                        "seq": 272,
                        "event": "audio",
                        "start": 0,
                        "end": 1
                    })],
                })
            }
            fn get_pcm(&mut self, id: &str, start: u64, end: u64) -> Result<Vec<u8>, TransportError> {
                assert_eq!(id, "paged");
                assert_eq!((start, end), (0, 1));
                self.pcm_calls += 1;
                Ok(self.pcm.clone())
            }
            fn post_stop(&mut self, _id: &str) -> Result<(), TransportError> {
                Ok(())
            }
        }
        let mut transport = Paged {
            pcm,
            requests: Vec::new(),
            pcm_calls: 0,
        };
        let mut progress = Vec::new();
        let end = drive(
            &request,
            &ring,
            &mut transport,
            &AtomicBool::new(false),
            |event| progress.push(event),
        );
        assert_eq!(transport.requests, vec![0, super::EVENT_PAGE_CAP as u64]);
        assert_eq!(transport.pcm_calls, 1);
        let committed = progress.iter().any(|event| {
            matches!(
                event,
                WorkerEvent::Window {
                    committed_sample_frames
                } if *committed_sample_frames > 0
            )
        });
        assert!(committed, "done before any committed audio");
        assert!(matches!(end, DriveEnd::Done { seconds } if seconds > 0.0));
        assert!(ring.commit() > 0);
        assert_eq!(ring.read_frame(0), Some((0.5, -0.25)));
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn the_session_body_uses_the_service_field_names() {
        let mut request = prepare("synth", "[Verse]\n Hi ", Some(900)).unwrap();
        request.bpm = Some(118);
        request.key = Some("B♭ major".into());
        request.metre = Some(4);
        request.seed = Some(42);
        let body = session_body(&request);
        assert_eq!(body["caption"], "synth");
        assert_eq!(body["lyrics"], "[Verse]\nHi");
        assert_eq!(body["duration"], 600);
        assert_eq!(body["abc"], true);
        assert_eq!(body["bpm"], 118);
        assert_eq!(body["keyscale"], "B♭ major");
        assert_eq!(body["timesignature"], 4);
        assert_eq!(body["seed"], 42);
        assert!(body.get("score").is_none());
    }
}
