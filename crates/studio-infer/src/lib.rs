//! The inference process. It does not link MLX, PyTorch, vLLM, nanovllm,
//! llama.cpp, or ggml. When `acemusic` is installed it drives that service.
//! When it is not, generation fails and the ring stays empty.

mod drive;
mod http;
mod mac;
mod weights;
mod writer;

use std::io::{self, BufRead, Write};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc;
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use studio_core::{
    engine_for, machine_from_probe, Engine, FailReason, Machine, PcmRing, SongRequest,
    WorkerCommand, WorkerEvent, MAX_DURATION_SECONDS, SAMPLE_RATE_HZ,
};

use crate::drive::{drive, DriveEnd};
use crate::http::{
    identity_is_acemusic, parse_loopback_origin, service_is_ready, HttpTransport, Origin,
};
use crate::weights::{default_model_dir, inspect_dir, watch};

pub use crate::drive::session_body;
pub use crate::http::parse_loopback_origin as loopback_origin;
pub use crate::writer::{Writer, WriterEnv, DEFAULT_MODEL as DEFAULT_WRITER_MODEL};

enum WriterJob {
    Warm,
    Write(Vec<studio_core::ChatMessage>, Arc<AtomicBool>),
}

/// The lyric writer's own thread. It owns the writer server, so the server
/// stays loaded between requests and goes away when this thread ends.
fn spawn_writer<W: Write + Send + 'static>(
    output: Arc<Mutex<W>>,
    quit: Arc<AtomicBool>,
) -> (mpsc::Sender<WriterJob>, JoinHandle<()>) {
    let (tx, rx) = mpsc::channel::<WriterJob>();
    let handle = thread::spawn(move || {
        let hardware = mac::MacHardware::detect();
        let share_memory = hardware.share_memory_between_models();
        let mut writer = Writer::new(WriterEnv::for_hardware(hardware));
        let mut send = |event: WorkerEvent| {
            let _ = emit(&output, &event);
        };
        while let Ok(job) = rx.recv() {
            match job {
                WriterJob::Warm => {
                    if !share_memory && writer.ensure_ready(&quit, &mut send).is_err() {
                        send(WorkerEvent::Writer {
                            status: studio_core::WriterStatus::Idle,
                        });
                    }
                }
                WriterJob::Write(messages, cancel) => {
                    let mut terminal = None;
                    writer.write(&messages, &cancel, &mut |event| match event {
                        WorkerEvent::Drafted { .. } | WorkerEvent::DraftFailed { .. } => {
                            terminal = Some(event);
                        }
                        _ => send(event),
                    });
                    if share_memory {
                        writer.unload_owned_server();
                        send(WorkerEvent::Writer {
                            status: studio_core::WriterStatus::Idle,
                        });
                    }
                    if let Some(event) = terminal.filter(|_| !cancel.load(Ordering::Relaxed)) {
                        send(event);
                    }
                }
            }
        }
    });
    (tx, handle)
}

#[derive(Clone, Debug)]
pub struct WorkerEnv {
    pub machine: Machine,
    pub bin: Option<PathBuf>,
    pub models: Option<PathBuf>,
    pub host: Option<String>,
    pub service_json: Option<String>,
}

impl WorkerEnv {
    pub fn detect() -> Self {
        let service_path = config_dir().join("service.json");
        Self {
            machine: probe_machine(),
            bin: find_acemusic_bin(),
            models: std::env::var_os("ACEMUSIC_MODELS")
                .map(PathBuf::from)
                .filter(|path| path.is_dir()),
            host: std::env::var("ACEMUSIC_HOST").ok(),
            service_json: std::fs::read_to_string(service_path).ok(),
        }
    }
}

pub fn run() -> io::Result<()> {
    let env = WorkerEnv::detect();
    let frames = u64::from(MAX_DURATION_SECONDS) * u64::from(SAMPLE_RATE_HZ);
    let path = std::env::temp_dir().join(format!("music-studio-{}.pcm", std::process::id()));
    let ring = PcmRing::create(&path, frames)?;
    let result = run_with(io::stdin().lock(), io::stdout(), env, ring);
    let _ = std::fs::remove_file(path);
    result.map(|_| ())
}

pub fn run_with<R, W>(input: R, output: W, env: WorkerEnv, ring: PcmRing) -> io::Result<W>
where
    R: BufRead,
    W: Write + Send + 'static,
{
    let output = Arc::new(Mutex::new(output));
    let engine = engine_for(env.machine);
    let model_dir = env
        .models
        .clone()
        .filter(|path| path.is_dir())
        .or_else(default_model_dir);
    let disk = model_dir.as_ref().map(|path| inspect_dir(path));
    let files_ready = env.bin.is_some() && disk.as_ref().is_some_and(|disk| disk.looks_complete);
    let weights_ready = Arc::new(AtomicBool::new(files_ready));
    if env.bin.is_some() {
        if let Some(disk) = disk.as_ref().filter(|disk| disk.partial) {
            emit(
                &output,
                &WorkerEvent::Weights {
                    total_bytes: 0,
                    present_bytes: disk.present_bytes,
                },
            )?;
        }
    }
    emit(&output, &ready_event(&engine, files_ready, ring.path()))?;
    let stop_watch = Arc::new(AtomicBool::new(false));
    let watch_handle = if env.bin.is_some() && !files_ready {
        env.bin.clone().map(|bin| {
            watch(
                bin,
                env.models.clone(),
                model_dir.clone(),
                Arc::new(AtomicU64::new(0)),
                Arc::clone(&weights_ready),
                Arc::clone(&stop_watch),
                Arc::clone(&output),
            )
        })
    } else {
        None
    };
    let mut cancel = Arc::new(AtomicBool::new(false));
    let mut session: Option<JoinHandle<()>> = None;
    let writer_quit = Arc::new(AtomicBool::new(false));
    let (writer_jobs, writer_handle) = spawn_writer(Arc::clone(&output), Arc::clone(&writer_quit));
    let mut writing = Arc::new(AtomicBool::new(false));
    for line in input.lines() {
        let line = line?;
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        let Ok(command) = serde_json::from_str::<WorkerCommand>(line) else {
            continue;
        };
        match command {
            WorkerCommand::Shutdown => break,
            WorkerCommand::Stop => cancel.store(true, Ordering::Relaxed),
            WorkerCommand::WarmWriter => {
                let _ = writer_jobs.send(WriterJob::Warm);
            }
            WorkerCommand::StopWriting => writing.store(true, Ordering::Relaxed),
            WorkerCommand::Write { messages } => {
                writing.store(true, Ordering::Relaxed);
                writing = Arc::new(AtomicBool::new(false));
                let _ = writer_jobs.send(WriterJob::Write(messages, Arc::clone(&writing)));
            }
            WorkerCommand::Generate { request } => {
                cancel.store(true, Ordering::Relaxed);
                if let Some(handle) = session.take() {
                    let _ = handle.join();
                }
                cancel = Arc::new(AtomicBool::new(false));
                let flag = Arc::clone(&cancel);
                let ready_flag = Arc::clone(&weights_ready);
                let env = env.clone();
                let path = ring.path().to_path_buf();
                let output = Arc::clone(&output);
                session = Some(thread::spawn(move || {
                    let Ok(song_ring) = PcmRing::open(&path) else {
                        let _ = emit(
                            &output,
                            &WorkerEvent::Failed {
                                reason: FailReason::Other,
                            },
                        );
                        return;
                    };
                    run_song(&env, &request, &song_ring, &flag, &ready_flag, &output);
                }));
            }
        }
    }
    cancel.store(true, Ordering::Relaxed);
    writing.store(true, Ordering::Relaxed);
    writer_quit.store(true, Ordering::Relaxed);
    drop(writer_jobs);
    let _ = writer_handle.join();
    stop_watch.store(true, Ordering::Relaxed);
    if let Some(handle) = session.take() {
        let _ = handle.join();
    }
    if let Some(handle) = watch_handle {
        let _ = handle.join();
    }
    let output = Arc::try_unwrap(output)
        .unwrap_or_else(|_| unreachable!("session thread still holds stdout"))
        .into_inner()
        .unwrap_or_else(|poison| poison.into_inner());
    Ok(output)
}

fn run_song(
    env: &WorkerEnv,
    request: &SongRequest,
    ring: &PcmRing,
    cancel: &AtomicBool,
    weights_ready: &AtomicBool,
    output: &Mutex<impl Write>,
) {
    if env.bin.is_none() || !weights_ready.load(Ordering::Acquire) {
        let _ = emit(
            output,
            &WorkerEvent::Failed {
                reason: FailReason::Weights,
            },
        );
        return;
    }
    let origin = match ensure_service(env) {
        Ok(origin) => origin,
        Err(()) => {
            eprintln!("music-studio: the ACE Music service did not become ready");
            let _ = emit(
                output,
                &WorkerEvent::Failed {
                    reason: FailReason::Runtime,
                },
            );
            return;
        }
    };
    let mut transport = HttpTransport::new(origin);
    let end = drive(request, ring, &mut transport, cancel, |event| {
        let _ = emit(output, &event);
    });
    let terminal = match end {
        DriveEnd::Done { seconds } => WorkerEvent::Done { seconds },
        DriveEnd::Stopped => WorkerEvent::Stopped,
        DriveEnd::Failed(reason) => WorkerEvent::Failed { reason },
    };
    let _ = emit(output, &terminal);
}

fn ready_event(engine: &Engine, weights: bool, ring: &Path) -> WorkerEvent {
    WorkerEvent::Ready {
        language_model: engine.language_model,
        audio: engine.audio,
        draft: engine.draft,
        weights,
        ring: ring.display().to_string(),
    }
}

pub(crate) fn emit(output: &Mutex<impl Write>, event: &WorkerEvent) -> io::Result<()> {
    let mut guard = output.lock().unwrap_or_else(|poison| poison.into_inner());
    serde_json::to_writer(&mut *guard, event)?;
    guard.write_all(b"\n")?;
    guard.flush()
}

pub fn service_args(machine: Machine, models: Option<&Path>) -> Vec<String> {
    let mut args = vec!["service".to_string(), "start".to_string()];
    match machine {
        Machine::AppleSilicon => args.extend(["--backend".into(), "mlx".into()]),
        Machine::Nvidia => args.extend([
            "--backend".into(),
            "pytorch".into(),
            "--lm-backend".into(),
            "vllm".into(),
        ]),
        Machine::Amd => args.extend([
            "--backend".into(),
            "pytorch".into(),
            "--lm-backend".into(),
            "nanovllm".into(),
        ]),
        Machine::Other => args.extend(["--backend".into(), "cpp".into()]),
    }
    if let Some(models) = models {
        args.push("--models".into());
        args.push(models.display().to_string());
    }
    args
}

pub fn candidate_origins(host: Option<&str>, service_json: Option<&str>) -> Vec<Origin> {
    if let Some(host) = host {
        return parse_loopback_origin(host).into_iter().collect();
    }
    let mut origins = Vec::new();
    if let Some(text) = service_json {
        if let Some(origin) = parse_loopback_origin(text) {
            origins.push(origin);
        }
    }
    for port in 23765..=23784 {
        let origin = Origin {
            host: "127.0.0.1".into(),
            port,
        };
        if !origins.contains(&origin) {
            origins.push(origin);
        }
    }
    origins
}

fn ensure_service(env: &WorkerEnv) -> Result<Origin, ()> {
    if let Some(origin) = find_live(env) {
        return Ok(origin);
    }
    let bin = env.bin.as_ref().ok_or(())?;
    let mut child = mac::native_command(bin)
        .args(service_args(env.machine, env.models.as_deref()))
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::inherit())
        .spawn()
        .map_err(|_| ())?;
    let started = Instant::now();
    loop {
        if let Some(origin) = find_live(env) {
            thread::spawn(move || {
                let _ = child.wait();
            });
            return Ok(origin);
        }
        match child.try_wait() {
            Ok(Some(status)) if status.success() => {
                return find_live(env).ok_or(());
            }
            Ok(Some(_)) => return Err(()),
            Ok(None) if started.elapsed() > Duration::from_secs(180) => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(());
            }
            Ok(None) => thread::sleep(Duration::from_millis(400)),
            Err(_) => return Err(()),
        }
    }
}

fn find_live(env: &WorkerEnv) -> Option<Origin> {
    for origin in candidate_origins(env.host.as_deref(), env.service_json.as_deref()) {
        if identity_is_acemusic(&origin) && service_is_ready(&origin) {
            return Some(origin);
        }
    }
    None
}

fn probe_machine() -> Machine {
    if cfg!(target_os = "macos") {
        return if mac::MacHardware::detect().apple_silicon {
            Machine::AppleSilicon
        } else {
            Machine::Other
        };
    }
    let nvidia = command_on_path(if cfg!(windows) {
        "nvidia-smi.exe"
    } else {
        "nvidia-smi"
    });
    let amd = if cfg!(windows) {
        command_on_path("rocm-smi.exe")
    } else {
        command_on_path("rocm-smi") || Path::new("/dev/kfd").exists()
    };
    machine_from_probe(std::env::consts::ARCH, std::env::consts::OS, nvidia, amd)
}

pub(crate) fn find_acemusic_bin() -> Option<PathBuf> {
    if let Some(path) = std::env::var_os("ACEMUSIC_BIN") {
        let path = PathBuf::from(path);
        if path.is_file() {
            return Some(path);
        }
    }
    let name = if cfg!(windows) {
        "acemusic.exe"
    } else {
        "acemusic"
    };
    let path = std::env::var_os("PATH")?;
    std::env::split_paths(&path)
        .map(|dir| dir.join(name))
        .find(|candidate| candidate.is_file())
}

fn command_on_path(name: &str) -> bool {
    let Some(path) = std::env::var_os("PATH") else {
        return false;
    };
    std::env::split_paths(&path).any(|dir| dir.join(name).is_file())
}

fn config_dir() -> PathBuf {
    if let Some(dir) = std::env::var_os("XDG_CONFIG_HOME") {
        return PathBuf::from(dir).join("acemusic");
    }
    let home = std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."));
    home.join(".config").join("acemusic")
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Cursor, Read};
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::Arc;
    use std::thread;
    use std::time::Duration;
    use studio_core::{prepare, AudioPath, Draft, LanguageModel};

    #[test]
    fn service_arguments_follow_the_machine() {
        assert_eq!(
            service_args(Machine::AppleSilicon, None),
            ["service", "start", "--backend", "mlx"]
        );
        assert_eq!(
            service_args(Machine::Nvidia, None),
            [
                "service",
                "start",
                "--backend",
                "pytorch",
                "--lm-backend",
                "vllm"
            ]
        );
        assert_eq!(
            service_args(Machine::Amd, None),
            [
                "service",
                "start",
                "--backend",
                "pytorch",
                "--lm-backend",
                "nanovllm"
            ]
        );
        let with_models = service_args(Machine::Other, Some(Path::new("/models")));
        assert_eq!(&with_models[..4], ["service", "start", "--backend", "cpp"]);
        assert_eq!(with_models[4], "--models");
        assert!(with_models[5].ends_with("models"));
    }

    #[test]
    fn an_explicit_host_is_the_only_candidate_and_a_public_host_is_none() {
        let origins = candidate_origins(Some("http://127.0.0.1:8776"), None);
        assert_eq!(origins.len(), 1);
        assert_eq!(origins[0].port, 8776);
        assert!(candidate_origins(Some("http://example.com:23765"), None).is_empty());
        let scanned = candidate_origins(None, Some("address http://127.0.0.1:23770 later"));
        assert_eq!(scanned[0].port, 23770);
        assert_eq!(scanned.len(), 20);
        assert_eq!(
            scanned.iter().filter(|origin| origin.port == 23770).count(),
            1
        );
    }

    #[test]
    fn a_machine_without_acemusic_fails_the_song_and_leaves_the_ring_empty() {
        let path =
            std::env::temp_dir().join(format!("music-studio-missing-{}.pcm", std::process::id()));
        let ring = PcmRing::create(&path, 8).unwrap();
        let env = WorkerEnv {
            machine: Machine::AppleSilicon,
            bin: None,
            models: None,
            host: None,
            service_json: None,
        };
        let request = prepare("quiet piano at night", "  ", None).unwrap();
        let mut script = serde_json::to_string(&WorkerCommand::Generate { request }).unwrap();
        script.push('\n');
        script.push_str(&serde_json::to_string(&WorkerCommand::Shutdown).unwrap());
        script.push('\n');
        let output = run_with(Cursor::new(script.into_bytes()), Vec::new(), env, ring).unwrap();
        let text = String::from_utf8(output).unwrap();
        let mut lines = text.lines();
        let ready: WorkerEvent = serde_json::from_str(lines.next().unwrap()).unwrap();
        match ready {
            WorkerEvent::Ready {
                weights,
                language_model,
                audio,
                draft,
                ..
            } => {
                assert!(!weights);
                assert_eq!(language_model, LanguageModel::Mlx);
                assert_eq!(audio, AudioPath::Mlx);
                assert_eq!(draft, Draft::On);
            }
            other => panic!("{other:?}"),
        }
        let failed: WorkerEvent = serde_json::from_str(lines.next().unwrap()).unwrap();
        assert_eq!(
            failed,
            WorkerEvent::Failed {
                reason: FailReason::Weights
            }
        );
        let reader = PcmRing::open(&path).unwrap();
        assert_eq!(reader.commit(), 0);
        assert_eq!(reader.read_frame(0), None);
        let _ = std::fs::remove_file(&path);
    }

    fn weight_tree(root: &std::path::Path, parts: bool) {
        for piece in ["lm", "drafter", "dit", "decoder"] {
            let dir = root.join(piece);
            std::fs::create_dir_all(&dir).unwrap();
            let name = if parts {
                "weights.safetensors.part"
            } else {
                "weights.safetensors"
            };
            std::fs::write(dir.join(name), vec![1_u8; 1_000_000]).unwrap();
        }
    }

    fn install_script(path: &std::path::Path, marker: &std::path::Path) {
        let body = format!("#!/bin/sh\nprintf '%s\\n' \"$1\" >> \"{}\"\n", marker.display());
        std::fs::write(path, body).unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mut perms = std::fs::metadata(path).unwrap().permissions();
            perms.set_mode(0o755);
            std::fs::set_permissions(path, perms).unwrap();
        }
    }

    /// Delivers Generate, waits until the ring has committed audio, then delivers Shutdown.
    /// Shutdown otherwise cancels the song before the spawned thread reaches the service.
    struct HoldShutdown {
        first: Vec<u8>,
        rest: Vec<u8>,
        pos: usize,
        stage: u8,
        ring_path: std::path::PathBuf,
    }

    impl Read for HoldShutdown {
        fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
            let n = {
                let data = self.fill_buf()?;
                let n = data.len().min(buf.len());
                buf[..n].copy_from_slice(&data[..n]);
                n
            };
            self.consume(n);
            Ok(n)
        }
    }

    impl std::io::BufRead for HoldShutdown {
        fn fill_buf(&mut self) -> std::io::Result<&[u8]> {
            if self.stage == 0 && self.pos >= self.first.len() {
                self.stage = 1;
                self.pos = 0;
            }
            if self.stage == 1 {
                let started = std::time::Instant::now();
                while started.elapsed() < Duration::from_secs(5) {
                    if PcmRing::open(&self.ring_path)
                        .map(|ring| ring.commit() > 0)
                        .unwrap_or(false)
                    {
                        break;
                    }
                    thread::sleep(Duration::from_millis(10));
                }
                self.stage = 2;
            }
            let source = if self.stage == 0 {
                &self.first
            } else if self.stage == 2 {
                &self.rest
            } else {
                return Ok(&[]);
            };
            if self.pos >= source.len() {
                self.stage = 3;
                return Ok(&[]);
            }
            Ok(&source[self.pos..])
        }

        fn consume(&mut self, amt: usize) {
            self.pos += amt;
        }
    }

    #[test]
    fn ready_weights_drive_a_scripted_service_and_incomplete_weights_do_not_start_one() {
        let root = std::env::temp_dir().join(format!(
            "studio-service-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&root);
        let ready_dir = root.join("ready");
        weight_tree(&ready_dir, false);
        let marker = root.join("invocations");
        let script = root.join("acemusic");
        install_script(&script, &marker);

        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let stop = Arc::new(AtomicBool::new(false));
        let stop_server = Arc::clone(&stop);
        listener.set_nonblocking(true).unwrap();
        let server = thread::spawn(move || {
            while !stop_server.load(Ordering::Relaxed) {
                match listener.accept() {
                    Ok((mut stream, _)) => {
                        let _ = stream.set_nonblocking(false);
                        let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
                        let mut buf = Vec::new();
                        let mut chunk = [0_u8; 2048];
                        while !buf.windows(4).any(|window| window == b"\r\n\r\n")
                            && buf.len() < 16_384
                        {
                            match stream.read(&mut chunk) {
                                Ok(0) => break,
                                Ok(n) => buf.extend_from_slice(&chunk[..n]),
                                Err(_) => break,
                            }
                        }
                        let text = String::from_utf8_lossy(&buf);
                        let line = text.lines().next().unwrap_or("");
                        let body: Vec<u8> = if line.starts_with("GET /api/identity") {
                            br#"{"service":"acemusic"}"#.to_vec()
                        } else if line.starts_with("GET /api/info") {
                            br#"{"readiness":"ready"}"#.to_vec()
                        } else if line.starts_with("POST /api/sessions") {
                            br#"{"id":"song1"}"#.to_vec()
                        } else if line.contains("/events") && line.contains("since=0") {
                            br#"{"status":"complete","events":[{"seq":10,"event":"metadata","metadata":{"bpm":90,"keyscale":"C major","timesignature":4,"duration":30,"language":"en"}},{"seq":23,"event":"audio","start":0,"end":2}]}"#.to_vec()
                        } else if line.contains("/events") {
                            br#"{"status":"complete","events":[]}"#.to_vec()
                        } else if line.contains("/pcm") {
                            let mut pcm = Vec::new();
                            pcm.extend_from_slice(&0.5_f32.to_le_bytes());
                            pcm.extend_from_slice(&(-0.25_f32).to_le_bytes());
                            pcm.extend_from_slice(&0.125_f32.to_le_bytes());
                            pcm.extend_from_slice(&0.75_f32.to_le_bytes());
                            pcm
                        } else {
                            b"{}".to_vec()
                        };
                        let head = format!(
                            "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                            body.len()
                        );
                        let _ = std::io::Write::write_all(&mut stream, head.as_bytes());
                        let _ = std::io::Write::write_all(&mut stream, &body);
                    }
                    Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                        thread::sleep(Duration::from_millis(10));
                    }
                    Err(_) => break,
                }
            }
        });

        let ring_path = root.join("ready.pcm");
        let ring = PcmRing::create(&ring_path, 16).unwrap();
        let env = WorkerEnv {
            machine: Machine::AppleSilicon,
            bin: Some(script.clone()),
            models: Some(ready_dir),
            host: Some(format!("http://127.0.0.1:{port}")),
            service_json: None,
        };
        let request = prepare("quiet piano", "", None).unwrap();
        let generate = serde_json::to_string(&WorkerCommand::Generate { request }).unwrap();
        let shutdown = serde_json::to_string(&WorkerCommand::Shutdown).unwrap();
        let output = run_with(
            HoldShutdown {
                first: format!("{generate}\n").into_bytes(),
                rest: format!("{shutdown}\n").into_bytes(),
                pos: 0,
                stage: 0,
                ring_path: ring_path.clone(),
            },
            Vec::new(),
            env,
            ring,
        )
        .unwrap();
        let text = String::from_utf8(output).unwrap();
        let mut saw_plan = false;
        for line in text.lines() {
            let event: WorkerEvent = serde_json::from_str(line).unwrap();
            if matches!(
                event,
                WorkerEvent::Plan {
                    bpm: 90,
                    metre: 4,
                    ..
                }
            ) {
                saw_plan = true;
            }
        }
        assert!(saw_plan, "{text}");
        let written = PcmRing::open(&ring_path).unwrap();
        assert!(written.commit() > 0, "scripted service committed no audio");
        assert_eq!(written.read_frame(0), Some((0.5, -0.25)));
        let invoked = std::fs::read_to_string(&marker).unwrap_or_default();
        assert!(
            !invoked.lines().any(|line| line == "service"),
            "ready weights spawned the binary: {invoked}"
        );

        let partial = root.join("partial");
        weight_tree(&partial, true);
        let ring_path = root.join("partial.pcm");
        let ring = PcmRing::create(&ring_path, 8).unwrap();
        let env = WorkerEnv {
            machine: Machine::AppleSilicon,
            bin: Some(script),
            models: Some(partial),
            host: None,
            service_json: None,
        };
        let request = prepare("quiet piano", "", None).unwrap();
        let mut script_in = serde_json::to_string(&WorkerCommand::Generate { request }).unwrap();
        script_in.push('\n');
        script_in.push_str(&serde_json::to_string(&WorkerCommand::Shutdown).unwrap());
        script_in.push('\n');
        let output = run_with(Cursor::new(script_in.into_bytes()), Vec::new(), env, ring).unwrap();
        let text = String::from_utf8(output).unwrap();
        assert!(
            text.contains("\"reason\":\"weights\""),
            "{text}"
        );
        assert_eq!(PcmRing::open(&ring_path).unwrap().commit(), 0);
        let invoked = std::fs::read_to_string(&marker).unwrap_or_default();
        assert!(
            !invoked.lines().any(|line| line == "service"),
            "incomplete weights started the service: {invoked}"
        );

        stop.store(true, Ordering::Relaxed);
        let _ = server.join();
        let _ = std::fs::remove_dir_all(&root);
    }
}
