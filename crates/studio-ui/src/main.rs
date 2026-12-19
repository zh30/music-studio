//! Music Studio's window. GPUI draws it. The model runs in a child process of
//! this same binary (`--infer`), which this process does not link a runtime into.
//!
//! Layout: a translucent library sidebar, and one song column. The column is
//! the prompt at rest; lyrics, plan, and score open on that same column, and the
//! song appears under the verb as soon as there is anything to hear.

mod menus;
mod playback;
mod theme;
mod wave;

use std::cell::Cell;
use std::env;
use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::rc::Rc;
use std::sync::mpsc::{self, Receiver};
use std::sync::Arc;
use std::thread;
use std::time::Duration;

use gpui::{
    canvas, div, fill, point, prelude::FluentBuilder, px, relative, size, AnyElement, App,
    AppContext, Bounds, ClipboardItem, Context, ElementInputHandler, EntityInputHandler,
    FocusHandle, Focusable, FontWeight, HighlightStyle, Hsla, InteractiveElement, IntoElement,
    MouseButton, MouseDownEvent, MouseMoveEvent, ParentElement, PathBuilder, Pixels, PromptLevel,
    QuitMode, Render, Rgba, SharedString, StatefulInteractiveElement, Styled, StyledText,
    Subscription, Task, TaskExt, TextLayout, TitlebarOptions, UTF16Selection, Window,
    WindowBackgroundAppearance, WindowBounds, WindowOptions,
};
use gpui_platform::application;
use menus::MenuState;
use playback::{Player, Source};
use studio_core::{
    default_library_dir, export_song, format_download, locale_from_lang, suggestions, t, Agent,
    CopyKey, ExportFile, FailReason, Field, Locale, PcmRing, Primary, PromptScreen, SongRecord,
    WorkerCommand, WorkerEvent, WriterFail, WriterStatus,
};
use studio_infer::run as run_infer;
use theme::{size as sz, Theme, MONO};
use wave::{clock, Wave, BARS};

struct Caret {
    field: Field,
    head: usize,
    anchor: usize,
    marked: Option<Range<usize>>,
}

/// Simple is the agent: ask in your own words. Advanced is the full prompt.
#[derive(Clone, Copy, PartialEq, Eq)]
enum View {
    Simple,
    Advanced,
}

/// What the song view under the verb is showing.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Showing {
    Nothing,
    /// The generation in the ring, finished or not.
    Live,
    /// A song from the library.
    Stored(u64),
}

struct Studio {
    focus: FocusHandle,
    locale: Locale,
    view: View,
    agent: Agent,
    /// The writer was asked to load once the inference process came up.
    writer_warmed: bool,
    theme: Theme,
    screen: PromptScreen,
    pump: Option<Task<()>>,
    worker: Option<WorkerProcess>,
    incoming: Option<Receiver<Incoming>>,
    ring: Option<PcmRing>,
    ring_generation: u64,
    hold_ribbon: bool,
    player: Player,
    /// Play the live ring as soon as the new song's first window lands.
    autoplay: bool,
    showing: Showing,
    /// The caption the song on screen was written from. The field may have moved on.
    song_title: String,
    selected: Option<u64>,
    wave: Wave,
    wave_raw: Vec<f32>,
    /// The ring commit the live wave was last drawn from.
    wave_commit: u64,
    wave_bounds: Rc<Cell<Bounds<Pixels>>>,
    sidebar_open: bool,
    plan_open: bool,
    score_open: bool,
    /// A field has the caret. Without it, Space plays and pauses.
    editing: bool,
    caret: Caret,
    caret_bounds: Rc<Cell<Option<Bounds<Pixels>>>>,
    drag: Option<(Field, TextLayout)>,
    exported: Option<PathBuf>,
    library_dir: PathBuf,
    menus: Option<MenuState>,
    _appearance: Subscription,
}

enum Incoming {
    Event(WorkerEvent),
    Gone,
}

struct WorkerProcess {
    child: Child,
    stdin: ChildStdin,
}

impl WorkerProcess {
    fn spawn() -> std::io::Result<(Self, Receiver<Incoming>)> {
        let mut child = Command::new(env::current_exe()?)
            .arg("--infer")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::inherit())
            .spawn()?;
        let stdin = child.stdin.take().expect("infer stdin");
        let stdout = child.stdout.take().expect("infer stdout");
        let (tx, rx) = mpsc::channel();
        thread::spawn(move || {
            let mut lines = BufReader::new(stdout).lines();
            while let Some(line) = lines.next() {
                let Ok(line) = line else { break };
                let line = line.trim();
                if line.is_empty() {
                    continue;
                }
                let Ok(event) = serde_json::from_str::<WorkerEvent>(line) else {
                    continue;
                };
                if tx.send(Incoming::Event(event)).is_err() {
                    return;
                }
            }
            let _ = tx.send(Incoming::Gone);
        });
        Ok((Self { child, stdin }, rx))
    }

    fn send(&mut self, command: &WorkerCommand) -> bool {
        let Ok(line) = serde_json::to_string(command) else {
            return false;
        };
        writeln!(self.stdin, "{line}").is_ok() && self.stdin.flush().is_ok()
    }
}

impl Drop for WorkerProcess {
    fn drop(&mut self) {
        if let Ok(line) = serde_json::to_string(&WorkerCommand::Shutdown) {
            let _ = writeln!(self.stdin, "{line}");
            let _ = self.stdin.flush();
        }
        thread::sleep(Duration::from_millis(50));
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

impl Studio {
    fn new(locale: Locale, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let (worker, incoming, notice) = match WorkerProcess::spawn() {
            Ok((worker, incoming)) => (Some(worker), Some(incoming), None),
            Err(_) => (None, None, Some(CopyKey::WorkerAbsent)),
        };
        let mut screen = PromptScreen::new(false);
        screen.notice = notice;
        let library_dir = default_library_dir();
        let _ = screen.load_library(&library_dir);
        let appearance = cx.observe_window_appearance(window, |studio, window, cx| {
            studio.theme = Theme::for_appearance(window.appearance());
            cx.notify();
        });
        let library_empty = screen.library().songs().is_empty();
        let mut studio = Self {
            focus: cx.focus_handle(),
            locale,
            view: View::Simple,
            agent: Agent::new(),
            writer_warmed: false,
            theme: Theme::for_appearance(window.appearance()),
            screen,
            pump: None,
            worker,
            incoming,
            ring: None,
            ring_generation: 0,
            hold_ribbon: false,
            player: Player::new(),
            autoplay: false,
            showing: Showing::Nothing,
            song_title: String::new(),
            selected: None,
            wave: Wave::default(),
            wave_raw: Vec::new(),
            wave_commit: 0,
            wave_bounds: Rc::new(Cell::new(Bounds::default())),
            sidebar_open: !library_empty,
            plan_open: false,
            score_open: false,
            editing: true,
            caret: Caret {
                field: Field::Ask,
                head: 0,
                anchor: 0,
                marked: None,
            },
            caret_bounds: Rc::new(Cell::new(None)),
            drag: None,
            exported: None,
            library_dir,
            menus: None,
            _appearance: appearance,
        };
        studio.screen.focus(Field::Ask);
        studio.sync_publish();
        studio
    }

    /// Text can change: a field has the caret, and it is not a song field while that song is written.
    fn can_edit(&self) -> bool {
        self.editing && (self.screen.focused == Field::Ask || !self.writing())
    }

    fn writing(&self) -> bool {
        self.screen.submitted.is_some()
    }

    /// Lyrics are sent only while the lyrics box is open. Closed means instrumental.
    fn sync_publish(&mut self) {
        let open = self.screen.lyrics_open;
        self.screen.set_publish_lyrics(open);
    }

    fn focus_field(&mut self, field: Field) {
        self.screen.focus(field);
        let len = self.focused_string().len();
        self.caret.field = field;
        self.caret.head = len;
        self.caret.anchor = len;
        self.caret.marked = None;
        self.editing = true;
    }

    fn attach_pump(&mut self, cx: &mut Context<Self>) {
        self.pump = Some(cx.spawn(async move |this, cx| loop {
            let alive = this
                .update(cx, |studio, cx| {
                    if studio.drain() {
                        cx.notify();
                    }
                })
                .is_ok();
            if !alive {
                break;
            }
            cx.background_executor()
                .timer(Duration::from_millis(30))
                .await;
        }));
    }

    /// One tick: worker events, the ring's commit, and the playhead.
    fn drain(&mut self) -> bool {
        let mut changed = false;
        let mut batch = Vec::new();
        if let Some(incoming) = &self.incoming {
            while let Ok(message) = incoming.try_recv() {
                batch.push(message);
            }
        }
        for message in batch {
            self.apply_incoming(message);
            changed = true;
        }
        if self.observe_ring() {
            changed = true;
        }
        if self.player.is_playing() {
            // A finished live song stops at its end like a stored one.
            if !self.writing() && self.player.is_live() {
                let available = self.player.available();
                if available > 0 && self.player.position() >= available {
                    self.player.set_playing(false);
                }
            }
            changed = true;
        }
        changed
    }

    fn apply_incoming(&mut self, message: Incoming) {
        match message {
            Incoming::Event(event) => {
                if matches!(
                    event,
                    WorkerEvent::Writer { .. }
                        | WorkerEvent::Drafting { .. }
                        | WorkerEvent::Drafted { .. }
                        | WorkerEvent::DraftFailed { .. }
                ) {
                    if let Some(draft) = self.agent.apply(&event) {
                        self.compose_draft(&draft);
                    }
                    return;
                }
                if matches!(&event, WorkerEvent::DraftFailed { .. }) {
                    if let Some(request) = self.agent.failed_request() {
                        self.screen.ask = request.to_string();
                        self.focus_field(Field::Ask);
                    }
                }
                if matches!(event, WorkerEvent::Ready { .. }) && !self.writer_warmed {
                    self.writer_warmed = true;
                    let _ = self.send(&WorkerCommand::WarmWriter);
                }
                let failed = matches!(
                    event,
                    WorkerEvent::Failed {
                        reason: FailReason::Weights | FailReason::Runtime | FailReason::Other,
                    }
                );
                let terminal =
                    failed || matches!(event, WorkerEvent::Done { .. } | WorkerEvent::Stopped);
                let ready_ring = match &event {
                    WorkerEvent::Ready { ring, .. } => Some(ring.clone()),
                    _ => None,
                };
                self.screen.apply(&event);
                if let Some(ring) = ready_ring {
                    match PcmRing::open(Path::new(&ring)) {
                        Ok(opened) => {
                            self.ring_generation = opened.generation();
                            self.ring = Some(opened);
                            if self.showing == Showing::Live {
                                self.reload_live_player();
                            }
                        }
                        Err(_) => self.screen.notice = Some(CopyKey::WorkerFailed),
                    }
                }
                if failed {
                    self.hold_ribbon = false;
                    self.autoplay = false;
                    if self.screen.committed_sample_frames() == 0 && self.showing == Showing::Live
                    {
                        self.showing = Showing::Nothing;
                    }
                }
                if terminal {
                    self.persist_song();
                }
                if self.flush_pending_generate() {
                    // ring observer will repaint on the next tick
                }
            }
            Incoming::Gone => {
                self.screen.detach();
                self.worker = None;
                self.hold_ribbon = false;
                self.autoplay = false;
            }
        }
    }

    fn observe_ring(&mut self) -> bool {
        let Some(ring) = self.ring.as_ref() else {
            return false;
        };
        let generation = ring.generation();
        let commit = ring.commit();
        if self.hold_ribbon && generation == self.ring_generation {
            return false;
        }
        if generation != self.ring_generation {
            self.ring_generation = generation;
            self.hold_ribbon = false;
            self.wave_raw.clear();
            self.wave_commit = 0;
        }
        let changed = commit != self.screen.committed_sample_frames();
        if changed {
            self.screen.apply(&WorkerEvent::Window {
                committed_sample_frames: commit,
            });
        }
        // The worker's own window events may already have moved the commit, so the wave keeps its own mark.
        let wave_changed = self.showing == Showing::Live && commit != self.wave_commit;
        if wave_changed {
            self.wave_commit = commit;
            let planned = self.screen.plan().map(|plan| plan.duration_seconds);
            self.wave.refresh_live(ring, &mut self.wave_raw, planned);
        }
        if self.autoplay && commit > 0 && self.showing == Showing::Live {
            self.autoplay = false;
            self.player.set_playing(true);
        }
        changed || wave_changed
    }

    fn activate_primary(&mut self) {
        self.sync_publish();
        if self.writing() || self.screen.committed_sample_frames() > 0 {
            self.persist_song();
        }
        let action = self.screen.primary_action();
        self.dispatch_primary(action);
    }

    fn dispatch_primary(&mut self, action: Primary) {
        let started = matches!(action, Primary::Submit(_)) && self.writing();
        if started {
            self.hold_ribbon = true;
            self.begin_live();
        }
        let sent = match action {
            Primary::Submit(request) => self.send(&WorkerCommand::Generate { request }),
            Primary::Stop => self.send(&WorkerCommand::Stop),
            Primary::Idle => true,
        };
        if !sent {
            self.screen.detach();
            self.worker = None;
        }
    }

    fn flush_pending_generate(&mut self) -> bool {
        let Some(request) = self.screen.take_ready_submit() else {
            return false;
        };
        self.hold_ribbon = true;
        self.begin_live();
        let sent = self.send(&WorkerCommand::Generate { request });
        if !sent {
            self.screen.detach();
            self.worker = None;
        }
        true
    }

    /// Send what the person typed to the lyric writer. A song being written is
    /// kept as far as it got, and the new draft becomes the next song.
    fn ask_agent(&mut self) {
        let request = self.screen.ask.trim().to_string();
        if request.is_empty() {
            return;
        }
        if self.worker.is_none() {
            self.screen.notice = Some(CopyKey::WorkerAbsent);
            return;
        }
        if self.writing() {
            self.persist_song();
            let _ = self.send(&WorkerCommand::Stop);
            self.screen.seal_generation();
        }
        if self.agent.writing() {
            let _ = self.send(&WorkerCommand::StopWriting);
        }
        let Some(messages) = self.agent.ask(&request) else {
            return;
        };
        if !self.send(&WorkerCommand::Write { messages }) {
            self.agent.cancel();
            self.screen.detach();
            self.worker = None;
            return;
        }
        self.screen.ask.clear();
        self.caret.head = 0;
        self.caret.anchor = 0;
        self.caret.marked = None;
        self.screen.notice = None;
        self.showing = Showing::Nothing;
        self.selected = None;
        self.exported = None;
        self.wave = Wave::default();
        self.player.load(Source::Silent, false);
        self.hold_ribbon = true;
    }

    /// A finished draft is generated straight away. The prompt holds the draft,
    /// so Advanced shows exactly what was sent.
    fn compose_draft(&mut self, draft: &studio_core::SongDraft) {
        let typed = std::mem::take(&mut self.screen.ask);
        let novice = self.view == View::Simple;
        self.screen.fill_from_draft(draft, novice);
        self.screen.ask = typed;
        self.screen.focus(if novice { Field::Ask } else { Field::Caption });
        self.sync_publish();
        self.activate_primary();
        let _ = self.flush_pending_generate();
    }

    fn stop_agent(&mut self) {
        if self.agent.writing() {
            let _ = self.send(&WorkerCommand::StopWriting);
            self.agent.cancel();
        }
    }

    /// The song view switches to the ring. Nothing plays until the new song's first window.
    fn begin_live(&mut self) {
        self.showing = Showing::Live;
        self.selected = None;
        self.exported = None;
        self.song_title = self.screen.title.clone().unwrap_or_else(|| {
            self.screen
                .submitted
                .as_ref()
                .map(|request| request.caption.clone())
                .unwrap_or_default()
        });
        self.wave = Wave::default();
        self.wave_raw.clear();
        self.wave_commit = 0;
        let source = self
            .ring
            .as_ref()
            .and_then(|ring| PcmRing::open(ring.path()).ok())
            .map(Source::Live)
            .unwrap_or(Source::Silent);
        self.player.load(source, false);
        self.autoplay = true;
    }

    fn reload_live_player(&mut self) {
        if self.showing != Showing::Live {
            return;
        }
        let play = self.player.is_playing();
        let source = self
            .ring
            .as_ref()
            .and_then(|ring| PcmRing::open(ring.path()).ok())
            .map(Source::Live)
            .unwrap_or(Source::Silent);
        self.player.load(source, play);
    }

    fn committed_audio(&self) -> Vec<f32> {
        self.ring
            .as_ref()
            .map(PcmRing::read_interleaved)
            .unwrap_or_default()
    }

    /// Keep a song that already has audio or a score. An empty handoff stays out of the library.
    fn persist_song(&mut self) {
        if self.showing != Showing::Live {
            return;
        }
        let audio = self.committed_audio();
        let has_score = self
            .screen
            .score()
            .is_some_and(|abc| !abc.trim().is_empty());
        if audio.is_empty() && !has_score {
            return;
        }
        if let Some(id) = self.screen.archive_current(&audio) {
            self.selected = Some(id);
            let _ = self.screen.save_library(&self.library_dir);
        }
    }

    fn redo(&mut self) {
        self.sync_publish();
        let audio = self.committed_audio();
        if let Some(request) = self.screen.redo_from_bar(&audio) {
            let _ = self.screen.save_library(&self.library_dir);
            self.hold_ribbon = true;
            let sent = self.send(&WorkerCommand::Generate { request });
            self.begin_live();
            if !sent {
                self.screen.detach();
                self.worker = None;
            }
        }
    }

    /// Show a library song: its inputs go back into the prompt, and its audio into the player.
    fn open_library_song(&mut self, id: u64, play: bool) {
        self.stop_agent();
        if self.writing() {
            self.persist_song();
            let _ = self.send(&WorkerCommand::Stop);
        }
        self.screen.seal_generation();
        self.screen.recall(id);
        let Some(song) = self.screen.library().get(id) else {
            return;
        };
        let audio = Arc::new(song.audio.clone());
        let planned = song.plan.as_ref().map(|plan| plan.duration_seconds);
        self.wave = Wave::from_samples(&audio, None.or(planned.filter(|_| audio.is_empty())));
        self.song_title = song.name().to_string();
        // A change asked for later starts from what this song actually was: its plan, not a guess.
        let plan = song.plan.as_ref();
        self.agent.resume_from(&studio_core::SongDraft {
            title: song.name().to_string(),
            style: song.caption.clone(),
            lyrics: song.lyrics.clone(),
            language: plan.map(|plan| plan.language.clone()).filter(|code| !code.is_empty()),
            bpm: plan.map(|plan| plan.bpm),
            key: plan.and_then(|plan| studio_core::key_spelling(&plan.key)),
            metre: plan.map(|plan| plan.metre),
            duration_seconds: plan.map(|plan| plan.duration_seconds),
        });
        self.showing = Showing::Stored(id);
        self.selected = Some(id);
        self.exported = None;
        self.autoplay = false;
        self.hold_ribbon = true;
        self.player.load(Source::Song(audio), play);
        self.score_open = self.score_open && self.screen.score().is_some();
        self.sync_publish();
        if self.view == View::Simple {
            self.screen.focus(Field::Ask);
        }
        self.editing = false;
    }

    fn new_song(&mut self) {
        self.stop_agent();
        self.agent.reset();
        if self.writing() {
            self.persist_song();
            let _ = self.send(&WorkerCommand::Stop);
        } else {
            self.persist_song();
        }
        self.screen.clear();
        self.showing = Showing::Nothing;
        self.selected = None;
        self.song_title.clear();
        self.wave = Wave::default();
        self.exported = None;
        self.autoplay = false;
        self.hold_ribbon = true;
        self.player.load(Source::Silent, false);
        self.plan_open = false;
        self.score_open = false;
        self.sync_publish();
        self.focus_field(if self.view == View::Simple {
            Field::Ask
        } else {
            Field::Caption
        });
    }

    fn set_view(&mut self, view: View) {
        self.view = view;
        self.focus_field(match view {
            View::Simple => Field::Ask,
            View::Advanced => Field::Caption,
        });
    }

    fn toggle_play(&mut self) {
        if self.player.available() == 0 {
            return;
        }
        let at_end = self.player.position() >= self.player.available();
        if !self.player.is_playing() && at_end && !(self.writing() && self.player.is_live()) {
            self.player.seek(0);
        }
        self.player.toggle();
    }

    fn seek_to_x(&mut self, x: Pixels) {
        let bounds = self.wave_bounds.get();
        if bounds.size.width <= px(0.0) {
            return;
        }
        let fraction = ((x - bounds.origin.x) / bounds.size.width).clamp(0.0, 1.0);
        let frame = (fraction as f64 * self.wave.total_frames as f64) as u64;
        let frame = frame.min(self.player.available().saturating_sub(1));
        self.player.seek(frame);
    }

    /// The song on screen as a record, whether or not the library has it yet.
    fn export_file(&mut self) -> Option<(ExportFile, String)> {
        match self.showing {
            Showing::Nothing => None,
            Showing::Stored(id) => {
                let song = self.screen.library().get(id)?;
                Some((export_song(song), song.caption.clone()))
            }
            Showing::Live => {
                if self.writing() {
                    let record = SongRecord {
                        id: 0,
                        title: self.screen.title.clone(),
                        caption: self.song_title.clone(),
                        lyrics: String::new(),
                        plan: None,
                        seed: None,
                        backend: String::new(),
                        precision: "released".into(),
                        abc: self.screen.score().map(str::to_string),
                        audio: self.committed_audio(),
                    };
                    Some((export_song(&record), self.song_title.clone()))
                } else {
                    self.persist_song();
                    let song = self.selected.and_then(|id| self.screen.library().get(id))?;
                    Some((export_song(song), song.caption.clone()))
                }
            }
        }
    }

    /// The system save panel. The score, when there is one, lands next to the audio.
    fn export(&mut self, cx: &mut Context<Self>) {
        let Some((file, caption)) = self.export_file() else {
            return;
        };
        if let Some(notice) = file.notice {
            self.screen.notice = Some(notice);
        }
        let directory = env::var_os("HOME")
            .map(|home| PathBuf::from(home).join("Downloads"))
            .filter(|dir| dir.is_dir())
            .unwrap_or_else(|| self.library_dir.clone());
        let name = format!("{}.wav", file_stem(&caption));
        let answer = cx.prompt_for_new_path(&directory, Some(&name));
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(path))) = answer.await else {
                return;
            };
            let mut ok = fs::write(&path, &file.audio_wav).is_ok();
            if let Some(score) = &file.score {
                ok &= fs::write(path.with_extension("abc"), score).is_ok();
            }
            let _ = this.update(cx, |studio, cx| {
                if ok {
                    studio.exported = Some(path);
                    if studio.screen.notice != Some(CopyKey::ExportAudioOnly) {
                        studio.screen.notice = Some(CopyKey::Exported);
                    }
                } else {
                    studio.screen.notice = Some(CopyKey::ExportFailed);
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn cover(&mut self) {
        let live = self
            .screen
            .score()
            .map(str::trim)
            .filter(|abc| !abc.is_empty())
            .is_some();
        if live {
            self.score_open = true;
            self.focus_field(Field::Score);
            return;
        }
        if self.writing() {
            self.screen.notice = Some(CopyKey::CoverNeedsSheetsage);
            return;
        }
        self.persist_song();
        if self.screen.cover_latest().is_ok() {
            self.score_open = true;
            self.focus_field(Field::Score);
        }
    }

    fn send(&mut self, command: &WorkerCommand) -> bool {
        self.worker
            .as_mut()
            .is_some_and(|worker| worker.send(command))
    }

    // ---- text editing -------------------------------------------------------

    fn focused_string(&self) -> String {
        self.screen.override_text(self.screen.focused).to_string()
    }

    fn selection_bytes(&mut self) -> (usize, usize) {
        let text = self.focused_string();
        if self.caret.field != self.screen.focused {
            self.caret.field = self.screen.focused;
            self.caret.head = text.len();
            self.caret.anchor = text.len();
            self.caret.marked = None;
        }
        self.caret.anchor = clamp_boundary(&text, self.caret.anchor);
        self.caret.head = clamp_boundary(&text, self.caret.head);
        let (a, h) = (self.caret.anchor, self.caret.head);
        (a.min(h), a.max(h))
    }

    fn edit_range(&mut self, start: usize, end: usize, text: &str) {
        let cursor = self.screen.replace_focused(start, end, text);
        self.caret.field = self.screen.focused;
        self.caret.head = cursor;
        self.caret.anchor = cursor;
        self.caret.marked = None;
    }

    fn insert_text(&mut self, text: &str) {
        if !self.can_edit() {
            return;
        }
        let (start, end) = self.selection_bytes();
        self.edit_range(start, end, text);
    }

    fn delete(&mut self, backward: bool) {
        if !self.can_edit() {
            return;
        }
        let (start, end) = self.selection_bytes();
        if start != end {
            self.edit_range(start, end, "");
            return;
        }
        let text = self.focused_string();
        if backward && start > 0 {
            self.edit_range(prev_boundary(&text, start), start, "");
        } else if !backward && start < text.len() {
            self.edit_range(start, next_boundary(&text, start), "");
        }
    }

    fn move_caret(&mut self, backward: bool, extend: bool) {
        let (start, end) = self.selection_bytes();
        if !extend && start != end {
            let pos = if backward { start } else { end };
            self.caret.head = pos;
            self.caret.anchor = pos;
            return;
        }
        let text = self.focused_string();
        let pos = if backward {
            prev_boundary(&text, self.caret.head)
        } else {
            next_boundary(&text, self.caret.head)
        };
        self.caret.head = pos;
        if !extend {
            self.caret.anchor = pos;
        }
    }

    fn jump_caret(&mut self, to_start: bool, extend: bool) {
        let _ = self.selection_bytes();
        self.caret.head = if to_start {
            0
        } else {
            self.focused_string().len()
        };
        if !extend {
            self.caret.anchor = self.caret.head;
        }
    }

    fn selected_text(&mut self) -> String {
        let (start, end) = self.selection_bytes();
        self.focused_string()
            .get(start..end)
            .unwrap_or("")
            .to_string()
    }

    fn visible_fields(&self) -> Vec<Field> {
        if self.view == View::Simple {
            return vec![Field::Ask];
        }
        let mut fields = vec![Field::Caption];
        if self.screen.lyrics_open {
            fields.push(Field::Lyrics);
        }
        if self.plan_open {
            fields.extend([
                Field::Bpm,
                Field::Key,
                Field::Metre,
                Field::Duration,
                Field::Seed,
            ]);
        }
        if self.score_open {
            fields.push(Field::Score);
        }
        fields
    }

    fn focus_cycle(&mut self, backward: bool) {
        let fields = self.visible_fields();
        let current = fields
            .iter()
            .position(|field| *field == self.screen.focused)
            .unwrap_or(0);
        let len = fields.len();
        let next = if !self.editing {
            0
        } else if backward {
            (current + len - 1) % len
        } else {
            (current + 1) % len
        };
        self.focus_field(fields[next]);
    }

    fn press_field(&mut self, field: Field, layout: &TextLayout, at: gpui::Point<Pixels>, shift: bool, clicks: usize) {
        if self.screen.focused != field || !self.editing {
            self.focus_field(field);
        }
        let text = self.focused_string();
        let index = if text.is_empty() {
            0
        } else {
            match layout.index_for_position(at) {
                Ok(index) | Err(index) => clamp_boundary(&text, index),
            }
        };
        if clicks >= 3 {
            self.caret.anchor = 0;
            self.caret.head = text.len();
        } else if clicks == 2 {
            let (start, end) = word_at(&text, index);
            self.caret.anchor = start;
            self.caret.head = end;
        } else {
            self.caret.head = index;
            if !shift {
                self.caret.anchor = index;
            }
            self.drag = Some((field, layout.clone()));
        }
        self.caret.marked = None;
    }

    fn drag_to(&mut self, at: gpui::Point<Pixels>) {
        let Some((field, layout)) = self.drag.clone() else {
            return;
        };
        if field != self.screen.focused {
            return;
        }
        let text = self.focused_string();
        if text.is_empty() {
            return;
        }
        let index = match layout.index_for_position(at) {
            Ok(index) | Err(index) => clamp_boundary(&text, index),
        };
        self.caret.head = index;
    }

    // ---- actions ------------------------------------------------------------

    fn on_generate(&mut self, _: &menus::Generate, _: &mut Window, cx: &mut Context<Self>) {
        if self.view == View::Simple && !self.screen.ask.trim().is_empty() {
            self.ask_agent();
        } else if self.writing() {
            // already generating
        } else if !self.screen.caption.trim().is_empty() {
            self.activate_primary();
        } else if self.screen.has_pending() {
            let _ = self.flush_pending_generate();
        }
        cx.notify();
    }

    fn on_stop(&mut self, _: &menus::Stop, _: &mut Window, cx: &mut Context<Self>) {
        if self.agent.writing() {
            self.stop_agent();
        } else if self.writing() {
            self.activate_primary();
        } else if self.screen.has_pending() {
            self.screen.clear_pending();
        }
        cx.notify();
    }

    fn on_play_pause(&mut self, _: &menus::PlayPause, _: &mut Window, cx: &mut Context<Self>) {
        self.toggle_play();
        cx.notify();
    }

    fn on_new_song(&mut self, _: &menus::NewSong, _: &mut Window, cx: &mut Context<Self>) {
        self.new_song();
        cx.notify();
    }

    fn on_export(&mut self, _: &menus::Export, _: &mut Window, cx: &mut Context<Self>) {
        self.export(cx);
        cx.notify();
    }

    fn on_toggle_lyrics(&mut self, _: &menus::ToggleLyrics, _: &mut Window, cx: &mut Context<Self>) {
        self.toggle_lyrics();
        cx.notify();
    }

    fn toggle_lyrics(&mut self) {
        if self.screen.lyrics_open {
            self.screen.lyrics_open = false;
            if self.screen.focused == Field::Lyrics {
                self.focus_field(Field::Caption);
            }
        } else {
            self.focus_field(Field::Lyrics);
        }
        self.sync_publish();
    }

    fn on_toggle_plan(&mut self, _: &menus::TogglePlan, _: &mut Window, cx: &mut Context<Self>) {
        self.toggle_plan();
        cx.notify();
    }

    fn toggle_plan(&mut self) {
        self.plan_open = !self.plan_open;
        if self.plan_open {
            self.focus_field(Field::Bpm);
        } else if matches!(
            self.screen.focused,
            Field::Bpm | Field::Key | Field::Metre | Field::Duration | Field::Seed
        ) {
            self.focus_field(Field::Caption);
        }
    }

    fn on_toggle_score(&mut self, _: &menus::ToggleScore, _: &mut Window, cx: &mut Context<Self>) {
        self.toggle_score();
        cx.notify();
    }

    fn toggle_score(&mut self) {
        self.score_open = !self.score_open;
        if self.score_open {
            self.focus_field(Field::Score);
        } else if self.screen.focused == Field::Score {
            self.focus_field(Field::Caption);
        }
    }

    fn on_toggle_sidebar(&mut self, _: &menus::ToggleSidebar, _: &mut Window, cx: &mut Context<Self>) {
        self.sidebar_open = !self.sidebar_open;
        cx.notify();
    }

    fn on_english(&mut self, _: &menus::UseEnglish, _: &mut Window, cx: &mut Context<Self>) {
        self.locale = Locale::En;
        cx.notify();
    }

    fn on_chinese(&mut self, _: &menus::UseChinese, _: &mut Window, cx: &mut Context<Self>) {
        self.locale = Locale::ZhHans;
        cx.notify();
    }

    fn on_minimize(&mut self, _: &menus::Minimize, window: &mut Window, _: &mut Context<Self>) {
        window.minimize_window();
    }

    fn on_zoom(&mut self, _: &menus::Zoom, window: &mut Window, _: &mut Context<Self>) {
        window.zoom_window();
    }

    fn on_about(&mut self, _: &menus::About, window: &mut Window, cx: &mut Context<Self>) {
        let message = format!("Music Studio {}", env!("CARGO_PKG_VERSION"));
        // The panel has one button, so its answer is not needed.
        drop(window.prompt(
            PromptLevel::Info,
            &message,
            Some("ACE-Music-V1-Flash"),
            &["OK"],
            cx,
        ));
    }

    fn on_cut(&mut self, _: &menus::Cut, _: &mut Window, cx: &mut Context<Self>) {
        let text = self.selected_text();
        if !text.is_empty() && self.can_edit() {
            cx.write_to_clipboard(ClipboardItem::new_string(text));
            self.delete(true);
            cx.notify();
        }
    }

    fn on_copy(&mut self, _: &menus::Copy, _: &mut Window, cx: &mut Context<Self>) {
        let text = self.selected_text();
        if !text.is_empty() {
            cx.write_to_clipboard(ClipboardItem::new_string(text));
        }
    }

    fn on_paste(&mut self, _: &menus::Paste, _: &mut Window, cx: &mut Context<Self>) {
        if let Some(text) = cx.read_from_clipboard().and_then(|item| item.text()) {
            let text = if field_is_multiline(self.screen.focused) {
                text
            } else {
                text.replace(['\n', '\r'], " ")
            };
            self.insert_text(&text);
            cx.notify();
        }
    }

    fn on_select_all(&mut self, _: &menus::SelectAll, _: &mut Window, cx: &mut Context<Self>) {
        let _ = self.selection_bytes();
        self.caret.anchor = 0;
        self.caret.head = self.focused_string().len();
        cx.notify();
    }

    fn on_backspace(&mut self, _: &menus::Backspace, _: &mut Window, cx: &mut Context<Self>) {
        self.delete(true);
        cx.notify();
    }

    fn on_delete(&mut self, _: &menus::Delete, _: &mut Window, cx: &mut Context<Self>) {
        self.delete(false);
        cx.notify();
    }

    fn on_left(&mut self, _: &menus::Left, _: &mut Window, cx: &mut Context<Self>) {
        self.move_caret(true, false);
        cx.notify();
    }

    fn on_right(&mut self, _: &menus::Right, _: &mut Window, cx: &mut Context<Self>) {
        self.move_caret(false, false);
        cx.notify();
    }

    fn on_select_left(&mut self, _: &menus::SelectLeft, _: &mut Window, cx: &mut Context<Self>) {
        self.move_caret(true, true);
        cx.notify();
    }

    fn on_select_right(&mut self, _: &menus::SelectRight, _: &mut Window, cx: &mut Context<Self>) {
        self.move_caret(false, true);
        cx.notify();
    }

    fn on_home(&mut self, _: &menus::Home, _: &mut Window, cx: &mut Context<Self>) {
        self.jump_caret(true, false);
        cx.notify();
    }

    fn on_end(&mut self, _: &menus::End, _: &mut Window, cx: &mut Context<Self>) {
        self.jump_caret(false, false);
        cx.notify();
    }

    fn on_select_home(&mut self, _: &menus::SelectHome, _: &mut Window, cx: &mut Context<Self>) {
        self.jump_caret(true, true);
        cx.notify();
    }

    fn on_select_end(&mut self, _: &menus::SelectEnd, _: &mut Window, cx: &mut Context<Self>) {
        self.jump_caret(false, true);
        cx.notify();
    }

    /// Return writes a line in the caption, lyrics, and score. In a plan field it
    /// generates, and in the agent's box it sends.
    fn on_newline(&mut self, _: &menus::Newline, _: &mut Window, cx: &mut Context<Self>) {
        if self.screen.focused == Field::Ask {
            self.ask_agent();
        } else if field_is_multiline(self.screen.focused) {
            self.insert_text("\n");
        } else if !self.writing() {
            self.activate_primary();
        }
        cx.notify();
    }

    fn on_soft_newline(&mut self, _: &menus::SoftNewline, _: &mut Window, cx: &mut Context<Self>) {
        if field_is_multiline(self.screen.focused) {
            self.insert_text("\n");
            cx.notify();
        }
    }

    fn on_show_simple(&mut self, _: &menus::ShowSimple, _: &mut Window, cx: &mut Context<Self>) {
        self.set_view(View::Simple);
        cx.notify();
    }

    fn on_show_advanced(&mut self, _: &menus::ShowAdvanced, _: &mut Window, cx: &mut Context<Self>) {
        self.set_view(View::Advanced);
        cx.notify();
    }

    fn on_next_field(&mut self, _: &menus::NextField, _: &mut Window, cx: &mut Context<Self>) {
        self.focus_cycle(false);
        cx.notify();
    }

    fn on_previous_field(&mut self, _: &menus::PreviousField, _: &mut Window, cx: &mut Context<Self>) {
        self.focus_cycle(true);
        cx.notify();
    }

    fn on_escape(&mut self, _: &menus::Escape, _: &mut Window, cx: &mut Context<Self>) {
        self.editing = false;
        self.drag = None;
        cx.notify();
    }

    fn sync_menus(&mut self, cx: &mut Context<Self>) {
        let state = MenuState {
            locale: self.locale,
            simple: self.view == View::Simple,
            sidebar_open: self.sidebar_open,
            lyrics_open: self.screen.lyrics_open,
            plan_open: self.plan_open,
            score_open: self.score_open,
            writing: self.writing(),
            has_audio: self.player.available() > 0,
            playing: self.player.is_playing(),
        };
        if self.menus.as_ref() != Some(&state) {
            menus::set_menus(cx, &state);
            self.menus = Some(state);
        }
    }
}

impl Drop for Studio {
    fn drop(&mut self) {
        self.worker = None;
    }
}

impl Focusable for Studio {
    fn focus_handle(&self, _cx: &App) -> FocusHandle {
        self.focus.clone()
    }
}

// ---- drawing -------------------------------------------------------------------

/// How a text field looks. The caption has no box; it is the page.
struct FieldLook {
    text_size: f32,
    line_height: f32,
    mono: bool,
    boxed: bool,
    min_h: f32,
    max_h: Option<f32>,
}

impl Studio {
    fn text_field(
        &mut self,
        id: &'static str,
        field: Field,
        placeholder: &str,
        look: FieldLook,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let theme = self.theme;
        let value = self.screen.override_text(field).to_string();
        let empty = value.is_empty();
        let active = self.screen.focused == field && self.can_edit();
        let (sel_start, sel_end) = if active {
            self.selection_bytes()
        } else {
            (0, 0)
        };
        let head = if active { self.caret.head } else { 0 };
        let shown: SharedString = if empty {
            placeholder.to_string().into()
        } else {
            value.clone().into()
        };
        let mut highlights = Vec::new();
        if field == Field::Lyrics && !empty {
            for range in section_tags(&value) {
                highlights.push((
                    range,
                    HighlightStyle {
                        color: Some(Hsla::from(theme.secondary)),
                        font_weight: Some(FontWeight::MEDIUM),
                        ..Default::default()
                    },
                ));
            }
        }
        if active && !empty && sel_start < sel_end {
            highlights.push((
                sel_start..sel_end,
                HighlightStyle {
                    background_color: Some(Hsla::from(theme.selection)),
                    ..Default::default()
                },
            ));
        }
        if let Some(marked) = self.caret.marked.clone().filter(|_| active && !empty) {
            highlights.push((
                marked,
                HighlightStyle {
                    underline: Some(gpui::UnderlineStyle {
                        thickness: px(1.0),
                        color: Some(Hsla::from(theme.ink)),
                        wavy: false,
                    }),
                    ..Default::default()
                },
            ));
        }
        let styled = StyledText::new(shown).with_highlights(merge_highlights(highlights));
        let layout = styled.layout().clone();
        let press_layout = layout.clone();
        let caret_layout = layout.clone();
        let caret_cell = Rc::clone(&self.caret_bounds);
        let caret_color = theme.ink;
        let line_h = px(look.line_height);
        let input = active.then(|| (self.focus.clone(), cx.entity()));

        let mut el = div()
            .id(id)
            .relative()
            .w_full()
            .min_h(px(look.min_h))
            .cursor_text()
            .text_size(px(look.text_size))
            .line_height(line_h)
            .text_color(if empty { theme.tertiary } else { theme.ink })
            .when(look.mono, |el| el.font_family(MONO))
            .when(look.boxed, |el| {
                el.px_3()
                    .py_2()
                    .rounded(px(sz::RADIUS))
                    .bg(theme.field)
                    .border_1()
                    .border_color(if active { theme.focus } else { gpui::transparent_black().into() })
            });
        if let Some(max_h) = look.max_h {
            el = el.max_h(px(max_h)).overflow_y_scroll();
        }
        el.on_mouse_down(
            MouseButton::Left,
            cx.listener(move |studio, event: &MouseDownEvent, window, cx| {
                studio.press_field(
                    field,
                    &press_layout,
                    event.position,
                    event.modifiers.shift,
                    event.click_count,
                );
                window.focus(&studio.focus, cx);
                cx.stop_propagation();
                cx.notify();
            }),
        )
        .on_mouse_move(cx.listener(move |studio, event: &MouseMoveEvent, _, cx| {
            if event.pressed_button == Some(MouseButton::Left)
                && studio.drag.as_ref().is_some_and(|(f, _)| *f == field)
            {
                studio.drag_to(event.position);
                cx.notify();
            }
        }))
        .on_mouse_up(
            MouseButton::Left,
            cx.listener(|studio, _, _, _| studio.drag = None),
        )
        .child(styled)
        .children(input.map(|(focus, entity)| {
            canvas(
                |_, _, _| (),
                move |bounds, _, window, cx| {
                    if let Some(origin) = caret_layout.position_for_index(head) {
                        let caret = Bounds::new(origin, size(px(1.5), line_h));
                        window.paint_quad(fill(caret, caret_color));
                        caret_cell.set(Some(caret));
                    }
                    window.handle_input(&focus, ElementInputHandler::new(bounds, entity), cx);
                },
            )
            .absolute()
            .top_0()
            .left_0()
            .size_full()
        }))
        .into_any_element()
    }

    fn sidebar(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme;
        let locale = self.locale;
        let writing = self.writing();
        let selected = self.selected;
        let mut rows: Vec<AnyElement> = Vec::new();
        if writing && self.showing == Showing::Live {
            rows.push(
                sidebar_row(
                    theme,
                    ("song", 0u64),
                    self.song_title.clone(),
                    self.screen
                        .plan_text()
                        .unwrap_or_else(|| t(locale, CopyKey::WritingPlan).to_string()),
                    true,
                    true,
                )
                .into_any_element(),
            );
        }
        for song in self.screen.library().songs().iter().rev() {
            let id = song.id;
            let frames = (song.audio.len() / 2) as u64;
            let mut detail = song
                .plan
                .as_ref()
                .map(|plan| format!("{} · {}", plan.bpm, plan.key))
                .unwrap_or_default();
            if frames > 0 {
                if !detail.is_empty() {
                    detail.push_str(" · ");
                }
                detail.push_str(&clock(frames));
            }
            if song.lyrics.trim().is_empty() {
                if !detail.is_empty() {
                    detail.push_str(" · ");
                }
                detail.push_str(t(locale, CopyKey::Instrumental));
            }
            rows.push(
                sidebar_row(
                    theme,
                    ("song", id),
                    song.name().to_string(),
                    detail,
                    selected == Some(id) && !(writing && self.showing == Showing::Live),
                    false,
                )
                .on_click(cx.listener(move |studio, event: &gpui::ClickEvent, _, cx| {
                    studio.open_library_song(id, event.click_count() >= 2);
                    cx.notify();
                }))
                .into_any_element(),
            );
        }
        let empty = rows.is_empty();
        div()
            .id("sidebar")
            .w(px(sz::SIDEBAR_W))
            .h_full()
            .flex_none()
            .flex()
            .flex_col()
            .bg(theme.sidebar)
            .border_r_1()
            .border_color(theme.separator)
            .child(
                titlebar_strip("sidebar-titlebar")
                    .justify_end()
                    .pr_3()
                    .child(icon_button(theme, "sidebar-toggle", Icon::Sidebar, cx, |studio| {
                        studio.sidebar_open = false;
                    })),
            )
            .child(
                div().px_2().pb_2().child(
                    div()
                        .id("new-song")
                        .h(px(sz::CONTROL_H))
                        .px_2()
                        .flex()
                        .items_center()
                        .gap_2()
                        .rounded(px(6.0))
                        .cursor_pointer()
                        .text_size(px(sz::BODY))
                        .text_color(theme.ink)
                        .hover(move |style| style.bg(theme.hover))
                        .active(move |style| style.bg(theme.selected))
                        .on_click(cx.listener(|studio, _, _, cx| {
                            studio.new_song();
                            cx.notify();
                        }))
                        .child(icon(theme.secondary, Icon::Plus, 14.0))
                        .child(t(locale, CopyKey::NewSong).to_string()),
                ),
            )
            .child(
                div()
                    .px_4()
                    .pt_2()
                    .pb_1()
                    .text_size(px(sz::SMALL))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(theme.tertiary)
                    .child(t(locale, CopyKey::LibraryLabel).to_string()),
            )
            .child(
                div()
                    .id("library-scroll")
                    .flex_1()
                    .min_h(px(0.0))
                    .overflow_y_scroll()
                    .px_2()
                    .pb_2()
                    .flex()
                    .flex_col()
                    .gap(px(2.0))
                    .when(empty, |el| {
                        el.child(
                            div()
                                .px_2()
                                .py_1()
                                .text_size(px(sz::BODY))
                                .text_color(theme.tertiary)
                                .child(t(locale, CopyKey::LibraryEmpty).to_string()),
                        )
                    })
                    .children(rows),
            )
            .children(self.screen.engine_line.map(|key| {
                div()
                    .px_4()
                    .py_3()
                    .border_t_1()
                    .border_color(theme.separator)
                    .text_size(px(sz::SMALL))
                    .text_color(theme.tertiary)
                    .child(t(locale, key).to_string())
            }))
    }

    fn toolbar(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme;
        let locale = self.locale;
        let has_song = self.showing != Showing::Nothing && self.player.available() > 0;
        let has_score = self
            .screen
            .score()
            .is_some_and(|abc| !abc.trim().is_empty());
        let view = self.view;
        let switch = view_switch(theme, locale, view, cx);
        titlebar_strip("toolbar")
            .w_full()
            .px_4()
            .child(div().flex_1().flex().items_center().when(!self.sidebar_open, |el| {
                // Room for the traffic lights, then the way back to the library.
                el.pl(px(68.0))
                    .child(icon_button(theme, "sidebar-open", Icon::Sidebar, cx, |studio| {
                        studio.sidebar_open = true;
                    }))
            }))
            .child(switch)
            .child(
                div()
                    .flex_1()
                    .flex()
                    .items_center()
                    .justify_end()
                    .gap_1()
                    .when(has_song || has_score, |el| {
                        el.child(text_button(
                            theme,
                            "cover",
                            t(locale, CopyKey::CoverLabel).to_string(),
                            cx,
                            |studio, _| {
                                studio.view = View::Advanced;
                                studio.cover();
                            },
                        ))
                    })
                    .when(has_song, |el| {
                        el.child(text_button(
                            theme,
                            "export",
                            t(locale, CopyKey::ExportMenu).to_string(),
                            cx,
                            |studio, cx| studio.export(cx),
                        ))
                    }),
            )
    }

    /// Lyrics, Plan, Score: the three things a person can open on the prompt.
    fn disclosures(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme;
        let locale = self.locale;
        let lyrics_open = self.screen.lyrics_open;
        let lyrics_hint = (!lyrics_open || self.screen.lyrics.trim().is_empty())
            .then(|| t(locale, CopyKey::LyricsEmpty).to_string());
        div()
            .flex()
            .flex_row()
            .flex_wrap()
            .items_center()
            .gap_2()
            .child(chip(
                theme,
                "chip-lyrics",
                t(locale, CopyKey::LyricsLabel).to_string(),
                lyrics_open,
                cx,
                |studio| studio.toggle_lyrics(),
            ))
            .child(chip(
                theme,
                "chip-plan",
                t(locale, CopyKey::PlanLabel).to_string(),
                self.plan_open,
                cx,
                |studio| studio.toggle_plan(),
            ))
            .child(chip(
                theme,
                "chip-score",
                t(locale, CopyKey::ScoreLabel).to_string(),
                self.score_open,
                cx,
                |studio| studio.toggle_score(),
            ))
            .children(lyrics_hint.map(|hint| {
                div()
                    .pl_1()
                    .text_size(px(sz::SMALL))
                    .text_color(theme.tertiary)
                    .child(hint)
            }))
    }

    fn plan_overrides(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme;
        let locale = self.locale;
        let auto = t(locale, CopyKey::PlanAuto);
        let plan = self.screen.plan().cloned();
        let cells: [(&'static str, Field, CopyKey, String); 5] = [
            (
                "bpm",
                Field::Bpm,
                CopyKey::PlanBpm,
                plan.as_ref().map(|p| p.bpm.to_string()).unwrap_or_else(|| auto.into()),
            ),
            (
                "key",
                Field::Key,
                CopyKey::PlanKey,
                plan.as_ref().map(|p| p.key.clone()).unwrap_or_else(|| auto.into()),
            ),
            (
                "metre",
                Field::Metre,
                CopyKey::PlanMetre,
                plan.as_ref().map(|p| p.metre.to_string()).unwrap_or_else(|| auto.into()),
            ),
            (
                "duration",
                Field::Duration,
                CopyKey::PlanDuration,
                plan.as_ref()
                    .map(|p| p.duration_seconds.to_string())
                    .unwrap_or_else(|| auto.into()),
            ),
            (
                "seed",
                Field::Seed,
                CopyKey::PlanSeed,
                t(locale, CopyKey::SeedRandom).into(),
            ),
        ];
        let mut row = div().w_full().flex().flex_row().gap_2();
        for (id, field, label, placeholder) in cells {
            let input = self.text_field(
                id,
                field,
                &placeholder,
                FieldLook {
                    text_size: sz::BODY,
                    line_height: 18.0,
                    mono: false,
                    boxed: true,
                    min_h: sz::CONTROL_H + 4.0,
                    max_h: None,
                },
                cx,
            );
            row = row.child(
                div()
                    .flex_1()
                    .min_w(px(0.0))
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(
                        div()
                            .text_size(px(sz::SMALL))
                            .text_color(theme.secondary)
                            .child(t(locale, label).to_string()),
                    )
                    .child(input),
            );
        }
        row
    }

    fn score_editor(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme;
        let locale = self.locale;
        let score = self.screen.score().unwrap_or("").to_string();
        let can_regenerate = !self.writing() && !score.trim().is_empty();
        let can_redo = !self.writing() && score.contains('|') && self.player.available() > 0;
        let editor = self.text_field(
            "score-text",
            Field::Score,
            "X:1\nK:C\n…",
            FieldLook {
                text_size: 12.0,
                line_height: 18.0,
                mono: true,
                boxed: true,
                min_h: 140.0,
                max_h: Some(320.0),
            },
            cx,
        );
        div()
            .flex()
            .flex_col()
            .gap_2()
            .child(editor)
            .when(can_regenerate || can_redo, |el| {
                el.child(
                    div()
                        .flex()
                        .flex_row()
                        .gap_2()
                        .when(can_regenerate, |el| {
                            el.child(bordered_button(
                                theme,
                                "regenerate",
                                t(locale, CopyKey::ScoreRegenerate).to_string(),
                                cx,
                                |studio| studio.activate_primary(),
                            ))
                        })
                        .when(can_redo, |el| {
                            el.child(bordered_button(
                                theme,
                                "redo",
                                t(locale, CopyKey::ScoreRedoBar).to_string(),
                                cx,
                                |studio| studio.redo(),
                            ))
                        }),
                )
            })
    }

    /// The sentence beside the verb: a notice, or what the model is doing now.
    fn status_line(&self) -> Option<String> {
        let locale = self.locale;
        if let Some(key) = self.screen.notice {
            if key == CopyKey::WeightsDownloading && self.screen.downloading() {
                return None;
            }
            if key == CopyKey::Exported {
                let name = self
                    .exported
                    .as_ref()
                    .and_then(|path| path.file_name())
                    .map(|name| name.to_string_lossy().to_string());
                return Some(match name {
                    Some(name) => format!("{} {name}", t(locale, key)),
                    None => t(locale, key).to_string(),
                });
            }
            return Some(t(locale, key).to_string());
        }
        if self.screen.has_pending() && !self.writing() {
            if self.screen.downloading() {
                return None;
            }
            return Some(t(locale, CopyKey::PreparingLocal).to_string());
        }
        if self.writing() {
            let key = if self.screen.plan().is_none() {
                CopyKey::WritingPlan
            } else if self.screen.committed_sample_frames() == 0 {
                CopyKey::WritingFirstAudio
            } else {
                CopyKey::ReadyToListen
            };
            return Some(t(locale, key).to_string());
        }
        None
    }

    fn verb_row(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme;
        let writing = self.writing();
        let label = t(self.locale, self.screen.primary_label()).to_string();
        let hint = if writing {
            if cfg!(target_os = "macos") { "⌘." } else { "Ctrl+." }
        } else if cfg!(target_os = "macos") {
            "⌘↩"
        } else {
            "Ctrl+Enter"
        };
        let status = self.status_line();
        div()
            .w_full()
            .flex()
            .flex_row()
            .items_center()
            .justify_between()
            .gap_4()
            .child(
                div()
                    .flex_1()
                    .min_w(px(0.0))
                    .text_size(px(sz::BODY))
                    .line_height(px(18.0))
                    .text_color(theme.secondary)
                    .children(status),
            )
            .child(
                div()
                    .id("primary")
                    .h(px(32.0))
                    .pl_4()
                    .pr_3()
                    .flex_none()
                    .flex()
                    .items_center()
                    .gap_2()
                    .rounded_full()
                    .cursor_pointer()
                    .text_size(px(sz::BODY))
                    .font_weight(FontWeight::SEMIBOLD)
                    .map(|el| {
                        if writing {
                            el.border_1()
                                .border_color(theme.focus)
                                .text_color(theme.ink)
                                .hover(move |style| style.bg(theme.hover))
                        } else {
                            el.bg(theme.verb)
                                .text_color(theme.verb_text)
                                .hover(|style| style.opacity(0.9))
                        }
                    })
                    .active(|style| style.opacity(0.75))
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .on_click(cx.listener(|studio, _, _, cx| {
                        studio.activate_primary();
                        cx.notify();
                    }))
                    .child(label)
                    .child(
                        div()
                            .text_size(px(sz::SMALL))
                            .font_weight(FontWeight::NORMAL)
                            .opacity(0.55)
                            .child(hint),
                    ),
            )
    }

    fn download_view(&self) -> Option<impl IntoElement> {
        if !self.screen.downloading() {
            return None;
        }
        let theme = self.theme;
        let fraction = self.screen.download_fraction().unwrap_or(0.0).clamp(0.0, 1.0);
        Some(
            div()
                .id("download")
                .w_full()
                .flex()
                .flex_col()
                .gap_3()
                .child(
                    div()
                        .text_size(px(sz::BODY))
                        .text_color(theme.secondary)
                        .child(t(self.locale, CopyKey::WeightsDownloading).to_string()),
                )
                .children(self.screen.download_mark().map(|mark| {
                    div()
                        .text_size(px(56.0))
                        .line_height(px(60.0))
                        .font_weight(FontWeight::LIGHT)
                        .text_color(theme.ink)
                        .child(mark)
                }))
                .child(
                    div()
                        .w_full()
                        .h(px(4.0))
                        .rounded_full()
                        .bg(theme.field)
                        .child(div().h_full().rounded_full().w(relative(fraction)).bg(theme.ink)),
                )
                .children(self.screen.download_line().map(|line| {
                    div()
                        .text_size(px(sz::SMALL))
                        .text_color(theme.tertiary)
                        .child(line)
                })),
        )
    }

    /// The play control, the ribbon that is both the waveform and the seek bar, and the clock.
    fn player_row(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme;
        let writing = self.writing() && self.showing == Showing::Live;
        let available = self.player.available();
        let position = self.player.position().min(available);
        let playing = self.player.is_playing();
        let total = if writing {
            self.wave.total_frames.max(available)
        } else {
            available.max(1)
        };
        let wave = self.wave.clone();
        let bounds_cell = Rc::clone(&self.wave_bounds);
        let write_head = writing.then_some(available);
        let wave_total = wave.total_frames.max(1);
        div()
            .flex()
            .flex_row()
            .items_center()
            .gap_3()
            .child(
                div()
                    .id("play")
                    .size(px(36.0))
                    .flex_none()
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded_full()
                    .when(available > 0, |el| el.cursor_pointer())
                    .bg(theme.verb)
                    .opacity(if available > 0 { 1.0 } else { 0.35 })
                    .hover(|style| style.opacity(0.9))
                    .active(|style| style.opacity(0.75))
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .on_click(cx.listener(|studio, _, _, cx| {
                        studio.toggle_play();
                        cx.notify();
                    }))
                    .child(icon(
                        theme.verb_text,
                        if playing { Icon::Pause } else { Icon::Play },
                        14.0,
                    )),
            )
            .child(
                div()
                    .id("ribbon")
                    .flex_1()
                    .h(px(48.0))
                    .cursor_pointer()
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|studio, event: &MouseDownEvent, _, cx| {
                            studio.seek_to_x(event.position.x);
                            cx.stop_propagation();
                            cx.notify();
                        }),
                    )
                    .on_mouse_move(cx.listener(|studio, event: &MouseMoveEvent, _, cx| {
                        if event.pressed_button == Some(MouseButton::Left)
                            && studio.wave_bounds.get().contains(&event.position)
                        {
                            studio.seek_to_x(event.position.x);
                            cx.notify();
                        }
                    }))
                    .child(
                        canvas(
                            move |bounds, _, _| bounds_cell.set(bounds),
                            move |bounds, _, window, _| {
                                paint_wave(
                                    window, bounds, &wave, wave_total, position, write_head,
                                    theme,
                                );
                            },
                        )
                        .size_full(),
                    ),
            )
            .child(
                div()
                    .flex_none()
                    .min_w(px(76.0))
                    .flex()
                    .justify_end()
                    .text_size(px(sz::SMALL))
                    .text_color(theme.secondary)
                    .child(format!("{} / {}", clock(position), clock(total))),
            )
    }

    fn reveal_button(&mut self, cx: &mut Context<Self>) -> Option<impl IntoElement> {
        let path = self.exported.clone()?;
        Some(text_button(
            self.theme,
            "reveal",
            t(self.locale, CopyKey::ShowInFinder).to_string(),
            cx,
            move |_, cx| cx.reveal_path(&path),
        ))
    }

    /// The song under the verb in Advanced: its title, its plan, and the player.
    fn song_view(&mut self, cx: &mut Context<Self>) -> Option<impl IntoElement> {
        if self.showing == Showing::Nothing {
            return None;
        }
        let theme = self.theme;
        let plan = self.screen.plan_text();
        let title = if self.song_title.trim().is_empty() {
            self.screen.caption.clone()
        } else {
            self.song_title.clone()
        };
        let player = self.player_row(cx);
        let reveal = self.reveal_button(cx);
        Some(
            div()
                .id("song")
                .w_full()
                .flex()
                .flex_col()
                .gap_3()
                .pt_6()
                .border_t_1()
                .border_color(theme.separator)
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap_1()
                        .child(
                            div()
                                .text_size(px(sz::TITLE))
                                .line_height(px(20.0))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(theme.ink)
                                .child(title),
                        )
                        .children(plan.map(|plan| {
                            div()
                                .text_size(px(sz::BODY))
                                .text_color(theme.secondary)
                                .child(plan)
                        })),
                )
                .child(player)
                .children(reveal),
        )
    }

    // ---- simple view --------------------------------------------------------

    /// What the agent is doing, or what went wrong, in one sentence.
    fn agent_status(&self) -> Option<String> {
        let locale = self.locale;
        if let Some(reason) = self.agent.failed {
            return Some(
                t(
                    locale,
                    match reason {
                        WriterFail::Unavailable => CopyKey::AgentUnavailable,
                        WriterFail::Download => CopyKey::AgentDownloadFailed,
                        WriterFail::Runtime => CopyKey::AgentRuntimeFailed,
                        WriterFail::Empty => CopyKey::AgentEmpty,
                    },
                )
                .to_string(),
            );
        }
        match self.agent.writer {
            Some(WriterStatus::Downloading {
                present_bytes,
                total_bytes,
            }) => {
                return Some(format!(
                    "{} {}",
                    t(locale, CopyKey::AgentDownloading),
                    format_download(present_bytes, total_bytes)
                ))
            }
            Some(WriterStatus::Loading) => return Some(t(locale, CopyKey::AgentLoading).into()),
            _ => {}
        }
        if self.agent.writing() {
            return Some(t(locale, CopyKey::AgentThinking).to_string());
        }
        None
    }

    fn hero_status(&self) -> Option<String> {
        let locale = self.locale;
        if let Some(text) = self.agent_status() {
            return Some(text);
        }
        if self.screen.downloading() || self.agent.writer.is_some() {
            return Some(t(locale, CopyKey::PreparingLocal).to_string());
        }
        match self.screen.notice {
            Some(CopyKey::WorkerAbsent)
            | Some(CopyKey::WeightsMissing)
            | Some(CopyKey::WeightsDownloading)
            | Some(CopyKey::ServiceDidNotStart)
            | Some(CopyKey::WorkerFailed)
            | Some(CopyKey::CaptionRequired) => Some(t(locale, self.screen.notice.unwrap()).to_string()),
            _ => None,
        }
    }

    /// The box a person types into. At rest it is the page; in a conversation it
    /// sits at the bottom of the column and asks for a change.
    fn ask_box(&mut self, hero: bool, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme;
        let locale = self.locale;
        let placeholder = t(
            locale,
            if hero {
                CopyKey::AskPlaceholder
            } else {
                CopyKey::AskRefine
            },
        );
        let field = self.text_field(
            if hero { "ask-hero" } else { "ask" },
            Field::Ask,
            placeholder,
            FieldLook {
                text_size: if hero { 17.0 } else { 14.0 },
                line_height: if hero { 24.0 } else { 20.0 },
                mono: false,
                boxed: false,
                min_h: if hero { 72.0 } else { 20.0 },
                max_h: Some(if hero { 200.0 } else { 120.0 }),
            },
            cx,
        );
        let agent_busy = self.agent.writing();
        let music_busy = self.writing();
        let empty = self.screen.ask.trim().is_empty();
        let focused = self.screen.focused == Field::Ask && self.can_edit();
        let stop_mode = music_busy || (agent_busy && empty);
        let can_send = !empty && !music_busy;
        let label = t(
            locale,
            if stop_mode {
                CopyKey::Stop
            } else {
                CopyKey::AskSend
            },
        );
        div()
            .id(if hero { "ask-box-hero" } else { "ask-box" })
            .w_full()
            .flex()
            .flex_row()
            .items_end()
            .gap_3()
            .pl_4()
            .pr_2()
            .py_2()
            .rounded(px(if hero { 18.0 } else { 16.0 }))
            .bg(theme.field)
            .border_1()
            .border_color(if focused { theme.focus } else { theme.separator })
            .child(div().flex_1().min_w(px(0.0)).py_1().child(field))
            .child(
                div()
                    .id("ask-send")
                    .h(px(32.0))
                    .px_4()
                    .flex_none()
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded_full()
                    .text_size(px(sz::BODY))
                    .font_weight(FontWeight::SEMIBOLD)
                    .map(|el| {
                        if stop_mode {
                            el.border_1()
                                .border_color(theme.focus)
                                .text_color(theme.ink)
                                .cursor_pointer()
                                .hover(|style| style.bg(theme.hover))
                        } else {
                            el.bg(theme.verb)
                                .text_color(theme.verb_text)
                                .opacity(if can_send { 1.0 } else { 0.35 })
                                .when(can_send, |el| {
                                    el.cursor_pointer().hover(|style| style.opacity(0.9))
                                })
                        }
                    })
                    .active(|style| style.opacity(0.75))
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .on_click(cx.listener(|studio, _, _, cx| {
                        if studio.writing() {
                            studio.activate_primary();
                        } else if studio.agent.writing() && studio.screen.ask.trim().is_empty() {
                            studio.stop_agent();
                        } else {
                            studio.ask_agent();
                        }
                        cx.notify();
                    }))
                    .child(label.to_string()),
            )
    }

    /// The first screen: one question, one box, and a few things to try.
    fn simple_hero(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme;
        let locale = self.locale;
        let ask = self.ask_box(true, cx);
        let status = self.hero_status();
        let chips_label = t(locale, CopyKey::SuggestionsLabel);
        let mut chips = div().flex().flex_row().flex_wrap().gap_2();
        for (index, text) in suggestions(locale).iter().enumerate() {
            let text: &'static str = text;
            chips = chips.child(
                div()
                    .id(("suggestion", index))
                    .h(px(30.0))
                    .px_3()
                    .flex()
                    .items_center()
                    .rounded_full()
                    .cursor_pointer()
                    .border_1()
                    .border_color(theme.separator)
                    .text_size(px(sz::BODY))
                    .text_color(theme.secondary)
                    .hover(move |style| style.bg(theme.hover).text_color(theme.ink))
                    .active(move |style| style.bg(theme.selected))
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .on_click(cx.listener(move |studio, _, _, cx| {
                        studio.screen.ask = text.to_string();
                        studio.screen.focus(Field::Ask);
                        studio.ask_agent();
                        cx.notify();
                    }))
                    .child(text),
            );
        }
        div()
            .w_full()
            .pt(px(96.0))
            .flex()
            .flex_col()
            .gap_6()
            .child(
                div()
                    .text_size(px(30.0))
                    .line_height(px(36.0))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(theme.ink)
                    .child(t(locale, CopyKey::AskHeadline).to_string()),
            )
            .child(
                div()
                    .text_size(px(sz::BODY))
                    .line_height(px(22.0))
                    .text_color(theme.secondary)
                    .child(t(locale, CopyKey::AskSubheadline).to_string()),
            )
            .child(ask)
            .child(
                div()
                    .text_size(px(sz::SMALL))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(theme.tertiary)
                    .child(chips_label.to_string()),
            )
            .child(chips)
            .children(status.map(|text| {
                div()
                    .text_size(px(sz::BODY))
                    .text_color(theme.secondary)
                    .child(text)
            }))
    }

    /// One request and its song: what was asked, what the writer made of it, and the music.
    fn simple_song(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme;
        let locale = self.locale;
        let request = self.agent.request().map(str::to_string);
        let draft = self.agent.streaming();
        let settings = if self.agent.writing() {
            None
        } else {
            draft.as_ref().and_then(draft_settings)
        };
        let (title, style, lyrics) = match (&draft, self.showing) {
            (Some(draft), _) => (
                draft.title.clone(),
                draft.style.clone(),
                draft.lyrics.clone(),
            ),
            _ => (
                self.song_title.clone(),
                self.screen.caption.clone(),
                if self.screen.lyrics_open {
                    self.screen.lyrics.clone()
                } else {
                    String::new()
                },
            ),
        };
        let status = self.agent_status().or_else(|| self.status_line());
        let player = (self.showing != Showing::Nothing).then(|| self.player_row(cx));
        let reveal = self.reveal_button(cx);
        let plan = (self.showing != Showing::Nothing)
            .then(|| self.screen.plan_text())
            .flatten()
            .or(settings);
        let sings = studio_core::sings(&lyrics);
        let lyric_text = lyric_view(theme, &lyrics);
        let named = !title.trim().is_empty();
        div()
            .w_full()
            .pt_4()
            .flex()
            .flex_col()
            .gap_5()
            .children(request.map(|request| {
                div().w_full().flex().justify_end().child(
                    div()
                        .max_w(relative(0.8))
                        .px_4()
                        .py_2()
                        .rounded(px(16.0))
                        .bg(theme.field)
                        .text_size(px(14.0))
                        .line_height(px(20.0))
                        .text_color(theme.ink)
                        .child(request),
                )
            }))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .child(
                        div()
                            .min_h(px(34.0))
                            .text_size(px(26.0))
                            .line_height(px(34.0))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(theme.ink)
                            .child(title),
                    )
                    .when(!style.trim().is_empty(), |el| {
                        el.child(
                            div()
                                .text_size(px(sz::BODY))
                                .line_height(px(19.0))
                                .text_color(theme.secondary)
                                .child(style),
                        )
                    })
                    .children(plan.map(|plan| {
                        div()
                            .text_size(px(sz::SMALL))
                            .text_color(theme.tertiary)
                            .child(plan)
                    })),
            )
            .children(player)
            .children(status.map(|text| {
                div()
                    .text_size(px(sz::BODY))
                    .text_color(theme.secondary)
                    .child(text)
            }))
            .children(reveal)
            // While the draft streams, an empty lyric only means it has not arrived yet.
            .when(sings || (!self.agent.writing() && named), |el| {
                el.child(
                    div()
                        .pt_2()
                        .flex()
                        .flex_col()
                        .gap_2()
                        .child(
                            div()
                                .text_size(px(sz::SMALL))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(theme.tertiary)
                                .child(
                                    t(
                                        locale,
                                        if sings {
                                            CopyKey::LyricsLabel
                                        } else {
                                            CopyKey::Instrumental
                                        },
                                    )
                                    .to_string(),
                                ),
                        )
                        .when(sings, |el| el.child(lyric_text)),
                )
            })
    }
}

impl Render for Studio {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.sync_menus(cx);
        let theme = self.theme;
        let editing = self.can_edit();
        let mut column: Vec<AnyElement> = Vec::new();
        let mut footer: Option<AnyElement> = None;
        match self.view {
            View::Simple => {
                let conversation =
                    self.agent.has_conversation() || self.showing != Showing::Nothing;
                if conversation {
                    column.push(self.simple_song(cx).into_any_element());
                    footer = Some(self.ask_box(false, cx).into_any_element());
                } else {
                    column.push(self.simple_hero(cx).into_any_element());
                }
                if let Some(download) = self.download_view() {
                    column.push(download.into_any_element());
                }
            }
            View::Advanced => column = self.advanced_column(cx),
        }
        let sidebar = self.sidebar_open.then(|| self.sidebar(cx));
        let toolbar = self.toolbar(cx);
        let _ = window;

        div()
            .id("studio")
            .key_context(if editing { "Studio editing" } else { "Studio" })
            .track_focus(&self.focus)
            .on_action(cx.listener(Self::on_generate))
            .on_action(cx.listener(Self::on_stop))
            .on_action(cx.listener(Self::on_play_pause))
            .on_action(cx.listener(Self::on_new_song))
            .on_action(cx.listener(Self::on_export))
            .on_action(cx.listener(Self::on_toggle_lyrics))
            .on_action(cx.listener(Self::on_toggle_plan))
            .on_action(cx.listener(Self::on_toggle_score))
            .on_action(cx.listener(Self::on_toggle_sidebar))
            .on_action(cx.listener(Self::on_show_simple))
            .on_action(cx.listener(Self::on_show_advanced))
            .on_action(cx.listener(Self::on_english))
            .on_action(cx.listener(Self::on_chinese))
            .on_action(cx.listener(Self::on_minimize))
            .on_action(cx.listener(Self::on_zoom))
            .on_action(cx.listener(Self::on_about))
            .on_action(cx.listener(Self::on_cut))
            .on_action(cx.listener(Self::on_copy))
            .on_action(cx.listener(Self::on_paste))
            .on_action(cx.listener(Self::on_select_all))
            .on_action(cx.listener(Self::on_backspace))
            .on_action(cx.listener(Self::on_delete))
            .on_action(cx.listener(Self::on_left))
            .on_action(cx.listener(Self::on_right))
            .on_action(cx.listener(Self::on_select_left))
            .on_action(cx.listener(Self::on_select_right))
            .on_action(cx.listener(Self::on_home))
            .on_action(cx.listener(Self::on_end))
            .on_action(cx.listener(Self::on_select_home))
            .on_action(cx.listener(Self::on_select_end))
            .on_action(cx.listener(Self::on_newline))
            .on_action(cx.listener(Self::on_soft_newline))
            .on_action(cx.listener(Self::on_next_field))
            .on_action(cx.listener(Self::on_previous_field))
            .on_action(cx.listener(Self::on_escape))
            .size_full()
            .flex()
            .flex_row()
            .when(!cfg!(target_os = "macos"), |el| el.bg(theme.content))
            .text_color(theme.ink)
            .font_family(".SystemUIFont")
            .children(sidebar)
            .child(
                div()
                    .id("content")
                    .flex_1()
                    .min_w(px(0.0))
                    .h_full()
                    .flex()
                    .flex_col()
                    .bg(theme.content)
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|studio, _, window, cx| {
                            studio.editing = false;
                            window.focus(&studio.focus, cx);
                            cx.notify();
                        }),
                    )
                    .child(toolbar)
                    .child(
                        div()
                            .id("column-scroll")
                            .flex_1()
                            .min_h(px(0.0))
                            .overflow_y_scroll()
                            .flex()
                            .flex_col()
                            .items_center()
                            .child(
                                div()
                                    .w_full()
                                    .max_w(px(sz::COLUMN_MAX))
                                    .px_10()
                                    .pt_6()
                                    .pb_16()
                                    .flex()
                                    .flex_col()
                                    .gap_5()
                                    .children(column),
                            ),
                    )
                    .children(footer.map(|composer| {
                        div().w_full().flex().justify_center().child(
                            div()
                                .w_full()
                                .max_w(px(sz::COLUMN_MAX))
                                .px_10()
                                .pt_2()
                                .pb_6()
                                .child(composer),
                        )
                    })),
            )
    }
}

impl Studio {
    /// The full prompt: caption, the three disclosures, the verb, and the song.
    fn advanced_column(&mut self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let locale = self.locale;
        let mut column = vec![self.text_field(
            "caption",
            Field::Caption,
            t(locale, CopyKey::CaptionPlaceholder),
            FieldLook {
                text_size: sz::CAPTION,
                line_height: 32.0,
                mono: false,
                boxed: false,
                min_h: 64.0,
                max_h: Some(240.0),
            },
            cx,
        )];
        column.push(self.disclosures(cx).into_any_element());
        if self.screen.lyrics_open {
            column.push(self.text_field(
                "lyrics",
                Field::Lyrics,
                "[Verse]\n…\n[Chorus]\n…",
                FieldLook {
                    text_size: sz::BODY,
                    line_height: 20.0,
                    mono: false,
                    boxed: true,
                    min_h: 140.0,
                    max_h: Some(300.0),
                },
                cx,
            ));
        }
        if self.plan_open {
            column.push(self.plan_overrides(cx).into_any_element());
        }
        if self.score_open {
            column.push(self.score_editor(cx).into_any_element());
        }
        column.push(self.verb_row(cx).into_any_element());
        if let Some(download) = self.download_view() {
            column.push(download.into_any_element());
        }
        if let Some(song) = self.song_view(cx) {
            column.push(song.into_any_element());
        }
        column
    }
}

// ---- small pieces --------------------------------------------------------------

/// The strip the traffic lights sit in. Dragging it moves the window, and a
/// double click zooms, as a native titlebar does.
fn titlebar_strip(id: &'static str) -> gpui::Stateful<gpui::Div> {
    div()
        .id(id)
        .h(px(sz::TITLEBAR_H))
        .flex_none()
        .flex()
        .flex_row()
        .items_center()
        .on_mouse_down(MouseButton::Left, |event: &MouseDownEvent, window, cx| {
            if event.click_count >= 2 {
                window.titlebar_double_click();
            } else {
                window.start_window_move();
            }
            cx.stop_propagation();
        })
}

fn sidebar_row(
    theme: Theme,
    id: (&'static str, u64),
    title: String,
    detail: String,
    selected: bool,
    live: bool,
) -> gpui::Stateful<gpui::Div> {
    div()
        .id(id)
        .w_full()
        .px_2()
        .py(px(6.0))
        .rounded(px(6.0))
        .cursor_pointer()
        .flex()
        .flex_row()
        .items_center()
        .gap_2()
        .when(selected, |el| el.bg(theme.selected))
        .when(!selected, move |el| el.hover(move |style| style.bg(theme.hover)))
        .child(
            div()
                .flex_1()
                .min_w(px(0.0))
                .flex()
                .flex_col()
                .gap(px(1.0))
                .child(
                    div()
                        .text_size(px(sz::BODY))
                        .line_height(px(17.0))
                        .text_color(theme.ink)
                        .overflow_hidden()
                        .whitespace_nowrap()
                        .text_ellipsis()
                        .child(title),
                )
                .child(
                    div()
                        .text_size(px(sz::SMALL))
                        .line_height(px(14.0))
                        .text_color(theme.secondary)
                        .overflow_hidden()
                        .whitespace_nowrap()
                        .text_ellipsis()
                        .child(detail),
                ),
        )
        .when(live, |el| {
            el.child(div().size(px(6.0)).flex_none().rounded_full().bg(theme.signal))
        })
}

fn chip(
    theme: Theme,
    id: &'static str,
    label: String,
    open: bool,
    cx: &mut Context<Studio>,
    click: impl Fn(&mut Studio) + 'static,
) -> impl IntoElement {
    div()
        .id(id)
        .h(px(26.0))
        .px_3()
        .flex()
        .items_center()
        .rounded_full()
        .cursor_pointer()
        .text_size(px(sz::BODY))
        .map(|el| {
            if open {
                el.bg(theme.selected).text_color(theme.ink)
            } else {
                el.bg(theme.field)
                    .text_color(theme.secondary)
                    .hover(move |style| style.bg(theme.hover).text_color(theme.ink))
            }
        })
        .active(move |style| style.bg(theme.selected))
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .on_click(cx.listener(move |studio, _, _, cx| {
            click(studio);
            cx.notify();
        }))
        .child(label)
}

fn bordered_button(
    theme: Theme,
    id: &'static str,
    label: String,
    cx: &mut Context<Studio>,
    click: impl Fn(&mut Studio) + 'static,
) -> impl IntoElement {
    div()
        .id(id)
        .h(px(sz::CONTROL_H))
        .px_3()
        .flex()
        .items_center()
        .rounded(px(6.0))
        .cursor_pointer()
        .bg(theme.field)
        .border_1()
        .border_color(theme.separator)
        .text_size(px(sz::BODY))
        .text_color(theme.ink)
        .hover(move |style| style.bg(theme.hover))
        .active(move |style| style.bg(theme.selected))
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .on_click(cx.listener(move |studio, _, _, cx| {
            click(studio);
            cx.notify();
        }))
        .child(label)
}

fn text_button(
    theme: Theme,
    id: &'static str,
    label: String,
    cx: &mut Context<Studio>,
    click: impl Fn(&mut Studio, &mut Context<Studio>) + 'static,
) -> impl IntoElement {
    div()
        .id(id)
        .h(px(sz::CONTROL_H))
        .px_3()
        .flex()
        .items_center()
        .rounded(px(6.0))
        .cursor_pointer()
        .text_size(px(sz::BODY))
        .text_color(theme.secondary)
        .hover(move |style| style.bg(theme.hover).text_color(theme.ink))
        .active(move |style| style.bg(theme.selected))
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .on_click(cx.listener(move |studio, _, _, cx| {
            click(studio, cx);
            cx.notify();
        }))
        .child(label)
}

fn icon_button(
    theme: Theme,
    id: &'static str,
    kind: Icon,
    cx: &mut Context<Studio>,
    click: impl Fn(&mut Studio) + 'static,
) -> impl IntoElement {
    div()
        .id(id)
        .size(px(sz::CONTROL_H))
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(6.0))
        .cursor_pointer()
        .hover(move |style| style.bg(theme.hover))
        .active(move |style| style.bg(theme.selected))
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .on_click(cx.listener(move |studio, _, _, cx| {
            click(studio);
            cx.notify();
        }))
        .child(icon(theme.secondary, kind, 16.0))
}

/// The writer's tempo, key, metre and length as they stream in, in the plan line's form.
fn draft_settings(draft: &studio_core::SongDraft) -> Option<String> {
    let mut parts: Vec<String> = Vec::new();
    if let Some(bpm) = draft.bpm {
        parts.push(bpm.to_string());
    }
    if let Some(key) = &draft.key {
        parts.push(key.clone());
    }
    if let Some(metre) = draft.metre {
        parts.push(format!("{metre}/{}", if metre == 6 { 8 } else { 4 }));
    }
    if let Some(seconds) = draft.duration_seconds {
        parts.push(format!("{}:{:02}", seconds / 60, seconds % 60));
    }
    (!parts.is_empty()).then(|| parts.join(" · "))
}

/// Read-only lyrics: section tags quiet and medium, sung lines in ink.
fn lyric_view(theme: Theme, lyrics: &str) -> impl IntoElement {
    let text: SharedString = lyrics.trim().to_string().into();
    let highlights: Vec<(Range<usize>, HighlightStyle)> = section_tags(&text)
        .into_iter()
        .map(|range| {
            (
                range,
                HighlightStyle {
                    color: Some(Hsla::from(theme.tertiary)),
                    font_weight: Some(FontWeight::MEDIUM),
                    ..Default::default()
                },
            )
        })
        .collect();
    div()
        .text_size(px(14.0))
        .line_height(px(22.0))
        .text_color(theme.ink)
        .child(StyledText::new(text).with_highlights(highlights))
}

/// Simple and Advanced: one control, two names, like a native segmented control.
fn view_switch(theme: Theme, locale: Locale, view: View, cx: &mut Context<Studio>) -> impl IntoElement {
    let segment = |id: &'static str, label: CopyKey, target: View, cx: &mut Context<Studio>| {
        let selected = view == target;
        div()
            .id(id)
            .h(px(24.0))
            .px_3()
            .flex()
            .items_center()
            .rounded(px(6.0))
            .cursor_pointer()
            .text_size(px(sz::BODY))
            .when(selected, |el| {
                el.bg(theme.selected)
                    .text_color(theme.ink)
                    .font_weight(FontWeight::MEDIUM)
            })
            .when(!selected, move |el| {
                el.text_color(theme.secondary)
                    .hover(move |style| style.text_color(theme.ink))
            })
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_click(cx.listener(move |studio, _, _, cx| {
                studio.set_view(target);
                cx.notify();
            }))
            .child(t(locale, label).to_string())
    };
    div()
        .flex()
        .flex_row()
        .p(px(2.0))
        .gap(px(2.0))
        .rounded(px(8.0))
        .bg(theme.field)
        .child(segment("view-simple", CopyKey::ViewSimple, View::Simple, cx))
        .child(segment("view-advanced", CopyKey::ViewAdvanced, View::Advanced, cx))
}

#[derive(Clone, Copy)]
enum Icon {
    Play,
    Pause,
    Plus,
    Sidebar,
}

/// Glyphs drawn as geometry, so they look the same on every platform and font.
fn icon(color: Rgba, kind: Icon, side: f32) -> impl IntoElement {
    canvas(
        |_, _, _| (),
        move |bounds, _, window, _| {
            let o = bounds.origin;
            let s = px(side);
            let at = |x: f32, y: f32| point(o.x + s * x, o.y + s * y);
            let rect = |x: f32, y: f32, w: f32, h: f32| {
                Bounds::new(at(x, y), size(s * w, s * h))
            };
            match kind {
                Icon::Play => {
                    let mut path = PathBuilder::fill();
                    path.move_to(at(0.24, 0.12));
                    path.line_to(at(0.9, 0.5));
                    path.line_to(at(0.24, 0.88));
                    path.close();
                    if let Ok(path) = path.build() {
                        window.paint_path(path, color);
                    }
                }
                Icon::Pause => {
                    window.paint_quad(fill(rect(0.18, 0.12, 0.22, 0.76), color).corner_radii(px(1.0)));
                    window.paint_quad(fill(rect(0.6, 0.12, 0.22, 0.76), color).corner_radii(px(1.0)));
                }
                Icon::Plus => {
                    window.paint_quad(fill(rect(0.44, 0.1, 0.12, 0.8), color));
                    window.paint_quad(fill(rect(0.1, 0.44, 0.8, 0.12), color));
                }
                Icon::Sidebar => {
                    let outer = rect(0.05, 0.15, 0.9, 0.7);
                    window.paint_quad(
                        gpui::quad(
                            outer,
                            px(2.5),
                            gpui::transparent_black(),
                            px(1.25),
                            color,
                            gpui::BorderStyle::Solid,
                        ),
                    );
                    window.paint_quad(fill(rect(0.36, 0.15, 0.08, 0.7), color));
                }
            }
        },
    )
    .size(px(side))
    .flex_none()
}

/// Bars for written audio, dots for what is still to be written, the playhead
/// as the boundary between ink and quiet, and the write head in the signal color.
fn paint_wave(
    window: &mut Window,
    bounds: Bounds<Pixels>,
    wave: &Wave,
    total_frames: u64,
    position: u64,
    write_head: Option<u64>,
    theme: Theme,
) {
    let width = bounds.size.width;
    let height = bounds.size.height;
    let mid = bounds.origin.y + height / 2.0;
    let step = width / BARS as f32;
    let bar_w = (step * 0.62).max(px(1.0));
    let slice = wave.slice_frames();
    for index in 0..BARS {
        let x = bounds.origin.x + step * index as f32;
        let start = index as u64 * slice;
        match wave.peaks.get(index) {
            Some(peak) => {
                let h = (height * peak.max(0.04)).max(px(2.0));
                let color = if start < position { theme.ink } else { theme.tertiary };
                window.paint_quad(
                    fill(
                        Bounds::new(point(x, mid - h / 2.0), size(bar_w, h)),
                        color,
                    )
                    .corner_radii(bar_w / 2.0),
                );
            }
            None => {
                window.paint_quad(
                    fill(
                        Bounds::new(point(x, mid - px(1.0)), size(bar_w, px(2.0))),
                        theme.separator,
                    )
                    .corner_radii(px(1.0)),
                );
            }
        }
    }
    let total = total_frames.max(1) as f32;
    if let Some(head) = write_head {
        let x = bounds.origin.x + width * (head as f32 / total).clamp(0.0, 1.0);
        window.paint_quad(fill(
            Bounds::new(point(x - px(1.0), bounds.origin.y), size(px(2.0), height)),
            theme.signal,
        ));
    }
}

fn field_is_multiline(field: Field) -> bool {
    matches!(field, Field::Caption | Field::Lyrics | Field::Score)
}

/// `[Verse]`, `[Chorus]`, and the like: byte ranges of lines that are only a tag.
fn section_tags(text: &str) -> Vec<Range<usize>> {
    let mut ranges = Vec::new();
    let mut offset = 0;
    for line in text.split('\n') {
        let trimmed = line.trim();
        if trimmed.len() > 2 && trimmed.starts_with('[') && trimmed.ends_with(']') {
            let start = offset + (line.len() - line.trim_start().len());
            ranges.push(start..start + trimmed.len());
        }
        offset += line.len() + 1;
    }
    ranges
}

/// GPUI wants highlight ranges sorted and disjoint. Later entries win where they overlap.
fn merge_highlights(
    mut items: Vec<(Range<usize>, HighlightStyle)>,
) -> Vec<(Range<usize>, HighlightStyle)> {
    if items.len() <= 1 {
        return items;
    }
    let mut cuts: Vec<usize> = items
        .iter()
        .flat_map(|(range, _)| [range.start, range.end])
        .collect();
    cuts.sort_unstable();
    cuts.dedup();
    let mut out: Vec<(Range<usize>, HighlightStyle)> = Vec::new();
    for pair in cuts.windows(2) {
        let (start, end) = (pair[0], pair[1]);
        let mut style: Option<HighlightStyle> = None;
        for (range, item) in &items {
            if range.start <= start && end <= range.end {
                style = Some(match style {
                    Some(base) => base.highlight(*item),
                    None => *item,
                });
            }
        }
        if let Some(style) = style {
            out.push((start..end, style));
        }
    }
    items.clear();
    out
}

fn word_at(text: &str, index: usize) -> (usize, usize) {
    let is_word = |ch: char| ch.is_alphanumeric() || ch == '_' || ch == '\'';
    let mut start = index;
    while start > 0 {
        let prev = prev_boundary(text, start);
        if !text[prev..start].chars().all(is_word) {
            break;
        }
        start = prev;
    }
    let mut end = index;
    while end < text.len() {
        let next = next_boundary(text, end);
        if !text[end..next].chars().all(is_word) {
            break;
        }
        end = next;
    }
    (start, end)
}

/// A file name from the caption: its first words, without path separators.
fn file_stem(caption: &str) -> String {
    let cleaned: String = caption
        .chars()
        .map(|ch| if "/\\:*?\"<>|\n\r\t".contains(ch) { ' ' } else { ch })
        .collect();
    let words: Vec<&str> = cleaned.split_whitespace().take(8).collect();
    if words.is_empty() {
        "Music Studio".to_string()
    } else {
        words.join(" ")
    }
}

impl EntityInputHandler for Studio {
    fn text_for_range(
        &mut self,
        range_utf16: Range<usize>,
        actual_range: &mut Option<Range<usize>>,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<String> {
        let text = self.focused_string();
        let start = offset_from_utf16(&text, range_utf16.start);
        let end = offset_from_utf16(&text, range_utf16.end).max(start);
        actual_range.replace(offset_to_utf16(&text, start)..offset_to_utf16(&text, end));
        Some(text.get(start..end).unwrap_or("").to_string())
    }

    fn selected_text_range(
        &mut self,
        _ignore_disabled_input: bool,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<UTF16Selection> {
        let text = self.focused_string();
        let reversed = self.caret.head < self.caret.anchor;
        let (start, end) = self.selection_bytes();
        Some(UTF16Selection {
            range: offset_to_utf16(&text, start)..offset_to_utf16(&text, end),
            reversed,
        })
    }

    fn marked_text_range(
        &self,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<Range<usize>> {
        let text = self.focused_string();
        self.caret
            .marked
            .as_ref()
            .map(|range| offset_to_utf16(&text, range.start)..offset_to_utf16(&text, range.end))
    }

    fn unmark_text(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.caret.marked = None;
        window.notify_text_input_changed(&self.focus);
        cx.notify();
    }

    fn replace_text_in_range(
        &mut self,
        range_utf16: Option<Range<usize>>,
        new_text: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.can_edit() {
            return;
        }
        let range = self.input_range(range_utf16);
        let new_text = if field_is_multiline(self.screen.focused) {
            new_text.to_string()
        } else {
            new_text.replace(['\n', '\r'], " ")
        };
        self.edit_range(range.start, range.end, &new_text);
        window.notify_text_input_changed(&self.focus);
        cx.notify();
    }

    fn replace_and_mark_text_in_range(
        &mut self,
        range_utf16: Option<Range<usize>>,
        new_text: &str,
        new_selected_range: Option<Range<usize>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.can_edit() {
            return;
        }
        let range = self.input_range(range_utf16);
        let origin = range.start;
        self.edit_range(range.start, range.end, new_text);
        self.caret.marked = (!new_text.is_empty()).then(|| origin..origin + new_text.len());
        if let Some(selected) = new_selected_range {
            self.caret.anchor = origin + offset_from_utf16(new_text, selected.start);
            self.caret.head = origin + offset_from_utf16(new_text, selected.end);
        }
        window.notify_text_input_changed(&self.focus);
        cx.notify();
    }

    fn bounds_for_range(
        &mut self,
        _range_utf16: Range<usize>,
        element_bounds: Bounds<Pixels>,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<Bounds<Pixels>> {
        // The IME panel opens at the caret painted last frame.
        Some(
            self.caret_bounds
                .get()
                .unwrap_or_else(|| Bounds::new(element_bounds.origin, size(px(2.0), px(20.0)))),
        )
    }

    fn character_index_for_point(
        &mut self,
        _point: gpui::Point<Pixels>,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<usize> {
        let text = self.focused_string();
        Some(offset_to_utf16(&text, self.caret.head))
    }

    fn set_selected_text_range(
        &mut self,
        range_utf16: Range<usize>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let text = self.focused_string();
        self.caret.field = self.screen.focused;
        self.caret.anchor = offset_from_utf16(&text, range_utf16.start);
        self.caret.head = offset_from_utf16(&text, range_utf16.end);
        window.notify_text_selection_changed(&self.focus);
        cx.notify();
    }

    fn text_length_utf16(
        &mut self,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<usize> {
        Some(self.focused_string().encode_utf16().count())
    }

    fn accepts_text_input(&self, _window: &mut Window, _cx: &mut Context<Self>) -> bool {
        self.can_edit()
    }
}

impl Studio {
    fn input_range(&mut self, range_utf16: Option<Range<usize>>) -> Range<usize> {
        let text = self.focused_string();
        if let Some(range) = range_utf16 {
            let start = offset_from_utf16(&text, range.start);
            let end = offset_from_utf16(&text, range.end).max(start);
            start..end
        } else if let Some(marked) = self.caret.marked.clone() {
            marked
        } else {
            let (start, end) = self.selection_bytes();
            start..end
        }
    }
}

fn offset_to_utf16(text: &str, offset: usize) -> usize {
    let offset = clamp_boundary(text, offset);
    text[..offset].encode_utf16().count()
}

fn offset_from_utf16(text: &str, utf16_index: usize) -> usize {
    let mut units = 0;
    for (index, ch) in text.char_indices() {
        if units >= utf16_index {
            return index;
        }
        units += ch.len_utf16();
    }
    text.len()
}

fn prev_boundary(text: &str, offset: usize) -> usize {
    let offset = clamp_boundary(text, offset);
    text[..offset]
        .char_indices()
        .next_back()
        .map(|(index, _)| index)
        .unwrap_or(0)
}

fn next_boundary(text: &str, offset: usize) -> usize {
    let offset = clamp_boundary(text, offset);
    text[offset..]
        .chars()
        .next()
        .map(|ch| offset + ch.len_utf8())
        .unwrap_or(offset)
}

fn clamp_boundary(text: &str, mut index: usize) -> usize {
    if index >= text.len() {
        return text.len();
    }
    while index > 0 && !text.is_char_boundary(index) {
        index -= 1;
    }
    index
}

fn main() {
    if env::args().any(|arg| arg == "--infer") {
        if let Err(error) = run_infer() {
            eprintln!("music-studio: {error}");
            std::process::exit(1);
        }
        return;
    }

    let locale = locale_from_lang(&env::var("LANG").unwrap_or_default());
    application()
        .with_quit_mode(QuitMode::LastWindowClosed)
        .run(move |cx: &mut App| {
            menus::bind_keys(cx);
            menus::register_app_actions(cx);
            let bounds = Bounds::centered(None, size(px(1120.0), px(760.0)), cx);
            cx.open_window(
                WindowOptions {
                    window_bounds: Some(WindowBounds::Windowed(bounds)),
                    titlebar: Some(TitlebarOptions {
                        title: Some(SharedString::from("Music Studio")),
                        appears_transparent: true,
                        traffic_light_position: Some(point(px(18.0), px(19.0))),
                    }),
                    window_background: if cfg!(target_os = "macos") {
                        WindowBackgroundAppearance::Blurred
                    } else {
                        WindowBackgroundAppearance::Opaque
                    },
                    window_min_size: Some(size(px(720.0), px(520.0))),
                    ..Default::default()
                },
                move |window, cx| {
                    let studio = cx.new(|cx| Studio::new(locale, window, cx));
                    studio.update(cx, |studio, cx| studio.attach_pump(cx));
                    let focus = studio.read(cx).focus.clone();
                    window.focus(&focus, cx);
                    studio
                },
            )
            .detach_and_log_err(cx);
            cx.activate(true);
        });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn section_tags_cover_only_tag_lines() {
        let text = "[Verse]\nNeon [on] water\n  [Chorus]  \n";
        let ranges = section_tags(text);
        assert_eq!(ranges.len(), 2);
        assert_eq!(&text[ranges[0].clone()], "[Verse]");
        assert_eq!(&text[ranges[1].clone()], "[Chorus]");
    }

    #[test]
    fn overlapping_highlights_become_disjoint_and_sorted() {
        let a = HighlightStyle {
            font_weight: Some(FontWeight::BOLD),
            ..Default::default()
        };
        let b = HighlightStyle {
            fade_out: Some(0.5),
            ..Default::default()
        };
        let merged = merge_highlights(vec![(0..6, a), (3..9, b)]);
        let ranges: Vec<_> = merged.iter().map(|(range, _)| range.clone()).collect();
        assert_eq!(ranges, vec![0..3, 3..6, 6..9]);
        assert_eq!(merged[1].1.font_weight, Some(FontWeight::BOLD));
        assert_eq!(merged[1].1.fade_out, Some(0.5));
    }

    #[test]
    fn a_double_click_selects_one_word() {
        assert_eq!(word_at("soft piano night", 7), (5, 10));
        assert_eq!(word_at("夜晚 钢琴", 0), (0, 6));
    }

    #[test]
    fn export_names_come_from_the_caption() {
        assert_eq!(file_stem("soft piano / night"), "soft piano night");
        assert_eq!(file_stem("   "), "Music Studio");
    }
}
