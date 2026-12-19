//! The window binary, started as the inference process, must answer on stdout
//! and must not invent samples when ACE-Music-V1-Flash is not installed.

use std::io::{BufRead, BufReader, Write};
use std::path::Path;
use std::process::{Command, Stdio};
use std::thread;
use std::time::Duration;

use studio_core::{prepare, FailReason, PcmRing, WorkerCommand, WorkerEvent};

#[test]
fn infer_process_reports_ready_and_does_not_invent_audio() {
    let exe = env!("CARGO_BIN_EXE_studio-ui");
    let mut child = Command::new(exe)
        .arg("--infer")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let pid = child.id();
    thread::spawn(move || {
        thread::sleep(Duration::from_secs(40));
        let _ = Command::new("kill").arg(pid.to_string()).status();
    });
    let mut stdin = child.stdin.take().unwrap();
    let stdout = child.stdout.take().unwrap();
    let mut lines = BufReader::new(stdout).lines();
    let mut ready = None;
    for _ in 0..8 {
        let event: WorkerEvent = serde_json::from_str(&lines.next().unwrap().unwrap()).unwrap();
        match event {
            WorkerEvent::Weights { .. } => {}
            WorkerEvent::Ready {
                weights,
                ring,
                language_model,
                audio,
                draft,
            } => {
                ready = Some((weights, ring, language_model, audio, draft));
                break;
            }
            other => panic!("expected ready, got {other:?}"),
        }
    }
    let (weights, ring, language_model, audio, draft) = ready.expect("ready");
    if cfg!(all(target_arch = "aarch64", target_os = "macos")) {
        assert_eq!(language_model, studio_core::LanguageModel::Mlx);
        assert_eq!(audio, studio_core::AudioPath::Mlx);
        assert_eq!(draft, studio_core::Draft::On);
    }
    let opened = PcmRing::open(Path::new(&ring)).unwrap();
    assert_eq!(opened.commit(), 0);
    if !weights {
        let request = prepare("quiet piano at night", "", None).unwrap();
        let line = serde_json::to_string(&WorkerCommand::Generate { request }).unwrap();
        writeln!(stdin, "{line}").unwrap();
        let failed = loop {
            let event: WorkerEvent = serde_json::from_str(&lines.next().unwrap().unwrap()).unwrap();
            match event {
                WorkerEvent::Weights { .. } => continue,
                other => break other,
            }
        };
        assert_eq!(
            failed,
            WorkerEvent::Failed {
                reason: FailReason::Weights
            }
        );
        assert_eq!(opened.commit(), 0);
        assert_eq!(opened.read_frame(0), None);
    }
    let line = serde_json::to_string(&WorkerCommand::Shutdown).unwrap();
    let _ = writeln!(stdin, "{line}");
    let _ = child.wait();
}
