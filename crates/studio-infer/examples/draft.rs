//! Run requests through the lyric writer exactly as the app does, and print
//! what it wrote and what the music model would be given.
//!
//! cargo run -p studio-infer --example draft -- "给妈妈的生日歌" "lo-fi beats to study to"

use std::sync::atomic::AtomicBool;
use std::time::Instant;

use studio_core::{finish_for, parse_draft, writer_messages, WorkerEvent};
use studio_infer::{Writer, WriterEnv};

fn main() {
    let requests: Vec<String> = std::env::args().skip(1).collect();
    let mut writer = Writer::new(WriterEnv::detect());
    let cancel = AtomicBool::new(false);
    let started = Instant::now();
    let mut ready = |event: WorkerEvent| {
        if let WorkerEvent::Writer { status } = event {
            eprintln!("[{:>5.1}s] writer {status:?}", started.elapsed().as_secs_f64());
        }
    };
    if let Err(reason) = writer.ensure_ready(&cancel, &mut ready) {
        eprintln!("writer not ready: {reason:?}");
        std::process::exit(1);
    }
    for request in requests {
        let begun = Instant::now();
        let mut first = None;
        let mut raw = String::new();
        let mut failed = None;
        writer.write(&writer_messages(&[], &request, None), &cancel, &mut |event| match event {
            WorkerEvent::Drafting { text } => {
                first.get_or_insert_with(|| begun.elapsed());
                raw = text;
            }
            WorkerEvent::Drafted { text } => raw = text,
            WorkerEvent::DraftFailed { reason } => failed = Some(reason),
            _ => {}
        });
        let seconds = begun.elapsed().as_secs_f64();
        println!("\n================ {request}");
        if let Some(reason) = failed {
            println!("FAILED: {reason:?}");
            continue;
        }
        println!(
            "first text {:.1}s, done {seconds:.1}s, {} chars",
            first.map(|d| d.as_secs_f64()).unwrap_or(0.0),
            raw.chars().count()
        );
        match finish_for(&request, parse_draft(&raw)) {
            Some(draft) => {
                println!("TITLE  {}", draft.title);
                println!("STYLE  {} ({} chars)", draft.style, draft.style.chars().count());
                println!(
                    "PLAN   lang={:?} bpm={:?} key={:?} metre={:?} length={:?}",
                    draft.language, draft.bpm, draft.key, draft.metre, draft.duration_seconds
                );
                println!("LYRICS ({} chars)\n{}", draft.lyrics.chars().count(), draft.lyrics);
            }
            None => println!("NO DRAFT. Raw:\n{raw}"),
        }
    }
}
