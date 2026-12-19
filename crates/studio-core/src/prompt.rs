//! State of the first screen. The window renders this. It does not generate audio
//! and it does not own the PCM ring.

use serde::{Deserialize, Serialize};

use crate::catalog::CopyKey;
use crate::engine::LanguageModel;
use crate::handoff::HandOffError;
use crate::protocol::WorkerEvent;
use crate::request::{clamp_duration, SongRequest, MAX_DURATION_SECONDS, SAMPLE_RATE_HZ};
use crate::song::{self, ExportFile, Library, SongRecord};
use crate::writer::{sings, SongDraft};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Field {
    /// What a person asks the agent for, in their own words.
    Ask,
    Caption,
    Lyrics,
    Bpm,
    Key,
    Metre,
    Duration,
    Seed,
    Score,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Primary {
    Submit(SongRequest),
    Stop,
    Idle,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlanLine {
    pub bpm: u32,
    pub key: String,
    pub metre: u8,
    pub duration_seconds: u32,
    pub language: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct PromptScreen {
    pub ask: String,
    /// A short name for the song, when the agent wrote one. The library shows it instead of the caption.
    pub title: Option<String>,
    pub caption: String,
    pub lyrics_open: bool,
    pub lyrics: String,
    pub focused: Field,
    pub worker_connected: bool,
    pub notice: Option<CopyKey>,
    pub engine_line: Option<CopyKey>,
    pub submitted: Option<SongRequest>,
    plan: Option<PlanLine>,
    score: Option<String>,
    committed_sample_frames: u64,
    /// Set when the files cannot yet load a song. Cleared when they are present.
    weights_known_missing: bool,
    language_model: Option<LanguageModel>,
    download: Option<ModelDownload>,
    draft_bpm: String,
    draft_key: String,
    draft_metre: String,
    draft_duration: String,
    draft_seed: String,
    /// Custom publishes the lyrics field. Idea keeps a draft on screen and sends none.
    publish_lyrics: bool,
    /// Lyrics actually handed to the worker for this generation.
    request_lyrics: Option<String>,
    library: Library,
    /// Bumps when a song is handed off, so a later archive does not overwrite it.
    generation_token: u64,
    archived_token: Option<u64>,
    /// A finished prompt waiting for the worker or ACE weights before Generate runs.
    pending_request: Option<SongRequest>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct ModelDownload {
    total_bytes: u64,
    present_bytes: u64,
}

impl PromptScreen {
    pub fn new(worker_connected: bool) -> Self {
        Self {
            ask: String::new(),
            title: None,
            caption: String::new(),
            lyrics_open: false,
            lyrics: String::new(),
            focused: Field::Caption,
            worker_connected,
            notice: None,
            engine_line: None,
            submitted: None,
            plan: None,
            score: None,
            committed_sample_frames: 0,
            weights_known_missing: false,
            language_model: None,
            download: None,
            draft_bpm: String::new(),
            draft_key: String::new(),
            draft_metre: String::new(),
            draft_duration: String::new(),
            draft_seed: String::new(),
            publish_lyrics: true,
            request_lyrics: None,
            library: Library::new(),
            generation_token: 0,
            archived_token: None,
            pending_request: None,
        }
    }

    /// New Song: an empty prompt. The library keeps whatever was on screen, and
    /// the engine, the worker, and the download state are untouched.
    pub fn clear(&mut self) {
        self.seal_generation();
        self.ask.clear();
        self.title = None;
        self.caption.clear();
        self.lyrics.clear();
        self.lyrics_open = false;
        self.focused = Field::Caption;
        self.plan = None;
        self.score = None;
        self.committed_sample_frames = 0;
        self.draft_bpm.clear();
        self.draft_key.clear();
        self.draft_metre.clear();
        self.draft_duration.clear();
        self.draft_seed.clear();
        self.request_lyrics = None;
        self.clear_transient_notice();
    }

    /// The agent's draft becomes the prompt: style as caption, lyrics open when
    /// they sing. With `novice_defaults`, tempo, key, and metre stay with the plan.
    pub fn fill_from_draft(&mut self, draft: &SongDraft, novice_defaults: bool) {
        self.clear();
        self.title = Some(draft.title.trim().to_string()).filter(|title| !title.is_empty());
        self.caption = draft.style.trim().to_string();
        self.lyrics = draft.lyrics.clone();
        self.lyrics_open = sings(&draft.lyrics);
        self.publish_lyrics = self.lyrics_open;
        if let Some(seconds) = draft.duration_seconds {
            self.draft_duration = clamp_duration(seconds).to_string();
        }
        if !novice_defaults {
            if let Some(bpm) = draft.bpm {
                self.draft_bpm = bpm.to_string();
            }
            if let Some(key) = &draft.key {
                self.draft_key = key.clone();
            }
            if let Some(metre) = draft.metre {
                self.draft_metre = metre.to_string();
            }
        }
    }

    pub fn clear_pending(&mut self) {
        self.pending_request = None;
    }

    pub fn has_pending(&self) -> bool {
        self.pending_request.is_some()
    }

    pub fn plan(&self) -> Option<&PlanLine> {
        self.plan.as_ref()
    }

    pub fn open_lyrics(&mut self) {
        self.lyrics_open = true;
        self.focused = Field::Lyrics;
    }

    pub fn focus(&mut self, field: Field) {
        if field == Field::Lyrics {
            self.lyrics_open = true;
        }
        self.focused = field;
    }

    /// Idea passes an empty lyric. Custom passes the lyric field. The draft itself stays.
    pub fn set_publish_lyrics(&mut self, publish: bool) {
        self.publish_lyrics = publish;
    }

    pub fn publish_lyrics(&self) -> bool {
        self.publish_lyrics
    }

    /// Replace a byte range in the focused field. The returned index is the cursor after the edit.
    pub fn replace_focused(&mut self, start: usize, end: usize, text: &str) -> usize {
        // The next request can be typed while a song is being written. The song's own fields cannot.
        if self.submitted.is_some() && self.focused != Field::Ask {
            return start;
        }
        let buf = self.focused_text();
        let start = clamp_boundary(buf, start);
        let end = clamp_boundary(buf, end).max(start);
        buf.replace_range(start..end, text);
        self.clear_transient_notice();
        start + text.len()
    }

    pub fn insert(&mut self, text: &str) {
        if self.submitted.is_some() {
            return;
        }
        self.focused_text().push_str(text);
        self.clear_transient_notice();
    }

    pub fn backspace(&mut self) {
        if self.submitted.is_some() {
            return;
        }
        self.focused_text().pop();
    }

    fn focused_text(&mut self) -> &mut String {
        match self.focused {
            Field::Ask => &mut self.ask,
            Field::Caption => &mut self.caption,
            Field::Lyrics => &mut self.lyrics,
            Field::Bpm => &mut self.draft_bpm,
            Field::Key => &mut self.draft_key,
            Field::Metre => &mut self.draft_metre,
            Field::Duration => &mut self.draft_duration,
            Field::Seed => &mut self.draft_seed,
            Field::Score => self.score.get_or_insert_with(String::new),
        }
    }

    /// Generate hands the request to the worker. Stop forgets a request already handed off.
    /// Neither path synthesizes audio.
    pub fn primary_action(&mut self) -> Primary {
        if self.submitted.take().is_some() {
            self.clear_pending();
            self.clear_transient_notice();
            return Primary::Stop;
        }
        match self.build_request() {
            Ok(request) => {
                if self.can_hand_off_now() {
                    self.start_request(request)
                } else {
                    self.queue_request(request)
                }
            }
            Err(HandOffError::EmptyCaption) => {
                self.clear_pending();
                self.notice = Some(CopyKey::CaptionRequired);
                Primary::Idle
            }
            Err(HandOffError::NoWorker) => Primary::Idle,
        }
    }

    /// Send a queued request once the worker and weights can take it.
    pub fn take_ready_submit(&mut self) -> Option<SongRequest> {
        if self.pending_request.is_none() || !self.can_hand_off_now() {
            return None;
        }
        let request = self.pending_request.take()?;
        match self.start_request(request) {
            Primary::Submit(request) => Some(request),
            _ => None,
        }
    }

    fn can_hand_off_now(&self) -> bool {
        self.worker_connected && !self.downloading() && !self.weights_known_missing
    }

    fn queue_request(&mut self, request: SongRequest) -> Primary {
        self.pending_request = Some(request);
        self.notice = if !self.worker_connected {
            Some(CopyKey::WorkerAbsent)
        } else if self.downloading() {
            Some(CopyKey::WeightsDownloading)
        } else {
            Some(CopyKey::WeightsMissing)
        };
        Primary::Idle
    }

    fn start_request(&mut self, request: SongRequest) -> Primary {
        self.pending_request = None;
        self.notice = None;
        self.plan = None;
        self.committed_sample_frames = 0;
        self.generation_token = self.generation_token.saturating_add(1);
        self.request_lyrics = Some(request.lyrics.clone());
        self.submitted = Some(request.clone());
        Primary::Submit(request)
    }

    fn build_request(&self) -> Result<SongRequest, HandOffError> {
        let lyrics = if self.publish_lyrics {
            self.lyrics.as_str()
        } else {
            ""
        };
        let duration = parse_u32(self.draft_duration.trim()).map(clamp_duration);
        let mut request = crate::request::prepare(self.caption.trim(), lyrics, duration).map_err(
            |error| match error {
                crate::request::RequestError::EmptyCaption => HandOffError::EmptyCaption,
            },
        )?;
        if let Some(bpm) = parse_u32(self.draft_bpm.trim()) {
            request.bpm = Some(bpm);
        }
        let key = self.draft_key.trim();
        if !key.is_empty() {
            request.key = Some(key.to_string());
        }
        if let Some(metre) =
            parse_u32(self.draft_metre.trim()).and_then(|metre| u8::try_from(metre).ok())
        {
            if metre > 0 {
                request.metre = Some(metre);
            }
        }
        if let Some(seed) = self.draft_seed.trim().parse::<u64>().ok() {
            request.seed = Some(seed);
        }
        if let Some(abc) = self.score.clone().filter(|abc| !abc.trim().is_empty()) {
            request.score = Some(abc);
        }
        Ok(request)
    }

    pub fn primary_label(&self) -> CopyKey {
        if self.submitted.is_some() {
            CopyKey::Stop
        } else {
            CopyKey::Generate
        }
    }

    pub fn apply(&mut self, event: &WorkerEvent) {
        match event {
            WorkerEvent::Ready {
                language_model,
                weights,
                ..
            } => {
                self.worker_connected = true;
                self.language_model = Some(*language_model);
                self.weights_known_missing = !weights;
                if *weights {
                    self.download = None;
                    self.engine_line = Some(inference_line(*language_model));
                    if self.pending_request.is_none()
                        && (self.notice == Some(CopyKey::WorkerAbsent)
                            || self.notice == Some(CopyKey::WeightsDownloading)
                            || self.notice == Some(CopyKey::WeightsMissing))
                    {
                        self.notice = None;
                    }
                } else if self.downloading() {
                    self.engine_line = Some(inference_line(*language_model));
                    self.notice = Some(CopyKey::WeightsDownloading);
                } else {
                    self.engine_line = None;
                    self.notice = Some(CopyKey::WeightsMissing);
                }
            }
            WorkerEvent::Weights {
                total_bytes,
                present_bytes,
            } => {
                if *total_bytes > 0 && *present_bytes >= *total_bytes {
                    self.finish_download();
                } else if *present_bytes > 0 || *total_bytes > 0 {
                    self.download = Some(ModelDownload {
                        total_bytes: *total_bytes,
                        present_bytes: *present_bytes,
                    });
                    self.weights_known_missing = true;
                    self.notice = Some(CopyKey::WeightsDownloading);
                    if let Some(model) = self.language_model {
                        self.engine_line = Some(inference_line(model));
                    }
                }
            }
            WorkerEvent::Plan {
                bpm,
                key,
                metre,
                duration_seconds,
                language,
            } => {
                self.plan = Some(PlanLine {
                    bpm: *bpm,
                    key: key.clone(),
                    metre: *metre,
                    duration_seconds: *duration_seconds,
                    language: language.clone(),
                });
            }
            WorkerEvent::Score { abc } => {
                self.score = Some(abc.clone());
            }
            WorkerEvent::Window {
                committed_sample_frames,
            } => {
                self.committed_sample_frames = *committed_sample_frames;
            }
            WorkerEvent::Done { .. } | WorkerEvent::Stopped => {
                self.submitted = None;
            }
            // The lyric writer belongs to the agent, not to the prompt.
            WorkerEvent::Writer { .. }
            | WorkerEvent::Drafting { .. }
            | WorkerEvent::Drafted { .. }
            | WorkerEvent::DraftFailed { .. } => {}
            WorkerEvent::Failed { reason } => {
                self.submitted = None;
                if matches!(reason, crate::protocol::FailReason::Weights) && self.downloading() {
                    self.weights_known_missing = true;
                    self.notice = Some(CopyKey::WeightsDownloading);
                } else {
                    self.notice = Some(match reason {
                        crate::protocol::FailReason::Weights => CopyKey::WeightsMissing,
                        crate::protocol::FailReason::Runtime => CopyKey::ServiceDidNotStart,
                        crate::protocol::FailReason::Other => CopyKey::WorkerFailed,
                    });
                    if matches!(reason, crate::protocol::FailReason::Weights) {
                        self.weights_known_missing = true;
                        self.engine_line = None;
                    }
                }
            }
        }
    }

    /// The inference process closed. Whatever it had published stays on the ribbon.
    pub fn detach(&mut self) {
        self.worker_connected = false;
        self.weights_known_missing = false;
        self.download = None;
        self.engine_line = None;
        self.submitted = None;
        self.pending_request = None;
        self.notice = Some(CopyKey::WorkerAbsent);
    }

    pub fn score(&self) -> Option<&str> {
        self.score.as_deref()
    }

    pub fn library(&self) -> &Library {
        &self.library
    }

    pub fn library_entries(&self) -> Vec<(u64, String, Option<String>)> {
        self.library
            .songs()
            .iter()
            .map(|song| {
                (
                    song.id,
                    song.caption.clone(),
                    song.plan.as_ref().map(format_plan),
                )
            })
            .collect()
    }

    pub fn override_text(&self, field: Field) -> &str {
        match field {
            Field::Bpm => &self.draft_bpm,
            Field::Key => &self.draft_key,
            Field::Metre => &self.draft_metre,
            Field::Duration => &self.draft_duration,
            Field::Seed => &self.draft_seed,
            Field::Score => self.score.as_deref().unwrap_or(""),
            Field::Caption => &self.caption,
            Field::Lyrics => &self.lyrics,
            Field::Ask => &self.ask,
        }
    }

    pub fn recall(&mut self, id: u64) {
        let Some(song) = self.library.get(id).cloned() else {
            return;
        };
        self.title = song.title;
        self.caption = song.caption;
        self.lyrics = song.lyrics;
        self.lyrics_open = !self.lyrics.is_empty();
        self.plan = song.plan;
        self.score = song.abc;
        if let Some(seed) = song.seed {
            self.draft_seed = seed.to_string();
        }
        self.submitted = None;
    }

    /// Drop the live handoff without writing another library row.
    pub fn seal_generation(&mut self) {
        self.archived_token = Some(self.generation_token);
        self.submitted = None;
    }

    /// Store the song that is on screen. A second call for the same handoff does not replace it.
    pub fn archive_current(&mut self, audio: &[f32]) -> Option<u64> {
        if self.archived_token == Some(self.generation_token) {
            return self.library.songs().last().map(|song| song.id);
        }
        let score_empty = self
            .score
            .as_ref()
            .map(|abc| abc.trim().is_empty())
            .unwrap_or(true);
        if self.caption.trim().is_empty() && audio.is_empty() && score_empty {
            return None;
        }
        let lyrics = self.request_lyrics.clone().unwrap_or_else(|| {
            if self.publish_lyrics {
                self.lyrics.clone()
            } else {
                String::new()
            }
        });
        let id = self.library.insert(SongRecord {
            id: 0,
            title: self.title.clone(),
            caption: self.caption.clone(),
            lyrics,
            plan: self.plan.clone(),
            seed: self.draft_seed.trim().parse().ok(),
            backend: backend_name(self.language_model),
            precision: "released".into(),
            abc: self.score.clone(),
            audio: audio.to_vec(),
        });
        self.archived_token = Some(self.generation_token);
        Some(id)
    }

    pub fn save_library(&self, dir: &std::path::Path) -> std::io::Result<()> {
        self.library.save(dir)
    }

    pub fn load_library(&mut self, dir: &std::path::Path) -> std::io::Result<()> {
        self.library = Library::load(dir)?;
        Ok(())
    }

    pub fn export_latest(&self) -> Option<ExportFile> {
        self.library.songs().last().map(song::export_song)
    }

    /// Use this song's score as the next cover. No score means the SheetSage sentence and no transcription.
    pub fn cover_latest(&mut self) -> Result<String, CopyKey> {
        let covered = self.library.songs().last().map(|song| {
            (
                song.audio.clone(),
                song.abc.clone(),
                song::cover_score(song).map(str::to_string),
            )
        });
        let Some((audio, abc_before, result)) = covered else {
            self.notice = Some(CopyKey::CoverNeedsSheetsage);
            return Err(CopyKey::CoverNeedsSheetsage);
        };
        match result {
            Ok(abc) => {
                self.score = Some(abc.clone());
                let stored = self.library.songs().last().expect("song");
                if stored.audio != audio || stored.abc != abc_before {
                    self.score = abc_before;
                }
                Ok(self.score.clone().unwrap_or(abc))
            }
            Err(key) => {
                self.notice = Some(key);
                Err(key)
            }
        }
    }

    /// Keep the stored song. The returned request carries only the score through the playhead bar.
    pub fn redo_from_bar(&mut self, audio: &[f32]) -> Option<SongRequest> {
        if self.caption.trim().is_empty() {
            self.notice = Some(CopyKey::CaptionRequired);
            return None;
        }
        let full = self.score.clone().filter(|abc| abc.contains('|'))?;
        let original = self.archive_current(audio)?;
        let stored_abc = self.library.get(original)?.abc.clone();
        let prefix = song::keep_through_bar(&full, self.playhead_bar());
        self.score = Some(prefix);
        self.committed_sample_frames = 0;
        self.generation_token = self.generation_token.saturating_add(1);
        self.notice = None;
        let request = self.build_request().ok()?;
        if self.library.get(original)?.abc != stored_abc {
            return None;
        }
        self.request_lyrics = Some(request.lyrics.clone());
        self.submitted = Some(request.clone());
        Some(request)
    }

    pub fn playhead_bar(&self) -> u32 {
        let Some(plan) = &self.plan else {
            return 1;
        };
        if plan.bpm == 0 || plan.metre == 0 {
            return 1;
        }
        let bar_frames =
            f64::from(plan.metre) * 60.0 / f64::from(plan.bpm) * f64::from(SAMPLE_RATE_HZ);
        if bar_frames < 1.0 {
            return 1;
        }
        let index = (self.committed_sample_frames as f64 / bar_frames).floor() as u32;
        index.saturating_add(1)
    }

    pub fn downloading(&self) -> bool {
        self.download.as_ref().is_some_and(|download| {
            download.total_bytes == 0 || download.present_bytes < download.total_bytes
        })
    }

    pub fn download_fraction(&self) -> Option<f32> {
        let download = self.download.as_ref()?;
        if download.total_bytes == 0 {
            return None;
        }
        Some(
            (download.present_bytes.min(download.total_bytes) as f32)
                / (download.total_bytes as f32),
        )
    }

    pub fn download_line(&self) -> Option<String> {
        self.download
            .as_ref()
            .map(|download| format_download(download.present_bytes, download.total_bytes))
    }

    /// The large numeral on the download figure. Absent until both amounts are known,
    /// and absent again once the figure clears.
    pub fn download_mark(&self) -> Option<String> {
        let fraction = self.download_fraction()?;
        if fraction <= 0.0 || fraction >= 1.0 {
            return None;
        }
        let percent = ((fraction * 100.0).round() as u32).min(99);
        Some(format!("{percent}%"))
    }

    fn finish_download(&mut self) {
        self.download = None;
        self.weights_known_missing = false;
        if matches!(
            self.notice,
            Some(CopyKey::WeightsDownloading) | Some(CopyKey::WeightsMissing)
        ) {
            self.notice = None;
        }
        if let Some(model) = self.language_model {
            self.engine_line = Some(inference_line(model));
        }
    }

    pub fn plan_text(&self) -> Option<String> {
        self.plan.as_ref().map(format_plan)
    }

    pub fn ribbon_head(&self) -> Option<f32> {
        if self.committed_sample_frames == 0 {
            None
        } else {
            Some(ribbon_fraction(
                self.committed_sample_frames,
                self.song_seconds(),
            ))
        }
    }

    pub fn playing_partial(&self) -> bool {
        self.submitted.is_some() && self.committed_sample_frames > 0
    }

    pub fn committed_sample_frames(&self) -> u64 {
        self.committed_sample_frames
    }

    fn song_seconds(&self) -> u32 {
        self.plan
            .as_ref()
            .map(|plan| plan.duration_seconds)
            .or_else(|| {
                self.submitted
                    .as_ref()
                    .and_then(|request| request.duration_seconds)
            })
            .unwrap_or(MAX_DURATION_SECONDS)
            .max(1)
    }

    fn clear_transient_notice(&mut self) {
        if matches!(
            self.notice,
            Some(CopyKey::WeightsMissing)
                | Some(CopyKey::WeightsDownloading)
                | Some(CopyKey::ServiceDidNotStart)
        ) {
            return;
        }
        self.notice = None;
    }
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

fn parse_u32(text: &str) -> Option<u32> {
    if text.is_empty() {
        None
    } else {
        text.parse().ok()
    }
}

fn backend_name(model: Option<LanguageModel>) -> String {
    match model {
        Some(LanguageModel::Mlx) => "mlx",
        Some(LanguageModel::Vllm) => "vllm",
        Some(LanguageModel::Transformers) => "transformers",
        Some(LanguageModel::Nanovllm) => "nanovllm",
        Some(LanguageModel::LlamaCpp) => "llama.cpp",
        None => "unknown",
    }
    .into()
}

pub fn format_download(present_bytes: u64, total_bytes: u64) -> String {
    let gib = |bytes: u64| bytes as f64 / 1024.0 / 1024.0 / 1024.0;
    if total_bytes == 0 {
        format!("{:.1} GiB", gib(present_bytes))
    } else {
        format!(
            "{:.1} / {:.1} GiB",
            gib(present_bytes.min(total_bytes)),
            gib(total_bytes)
        )
    }
}

pub fn format_plan(plan: &PlanLine) -> String {
    let denominator = if plan.metre == 6 { 8 } else { 4 };
    let minutes = plan.duration_seconds / 60;
    let seconds = plan.duration_seconds % 60;
    format!(
        "{} · {} · {}/{} · {}:{:02}",
        plan.bpm, plan.key, plan.metre, denominator, minutes, seconds
    )
}

pub fn ribbon_fraction(committed_frames: u64, duration_seconds: u32) -> f32 {
    let seconds = u64::from(duration_seconds.max(1));
    let total = seconds.saturating_mul(u64::from(SAMPLE_RATE_HZ)).max(1);
    (committed_frames as f32 / total as f32).clamp(0.0, 1.0)
}

fn inference_line(model: LanguageModel) -> CopyKey {
    match model {
        LanguageModel::Mlx => CopyKey::InferenceMlx,
        LanguageModel::Vllm => CopyKey::InferenceVllm,
        LanguageModel::Transformers => CopyKey::InferenceTransformers,
        LanguageModel::Nanovllm => CopyKey::InferenceNanovllm,
        LanguageModel::LlamaCpp => CopyKey::InferenceLlamaCpp,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::catalog::{CopyKey, Locale};
    use crate::engine::{AudioPath, Draft};
    use crate::protocol::{FailReason, WorkerEvent};
    use crate::request::is_instrumental;
    use crate::t;

    fn ready(weights: bool) -> WorkerEvent {
        WorkerEvent::Ready {
            language_model: LanguageModel::Mlx,
            audio: AudioPath::Mlx,
            draft: Draft::On,
            weights,
            ring: "/tmp/song.pcm".into(),
        }
    }

    #[test]
    fn a_draft_for_the_simple_view_leaves_plan_overrides_empty() {
        let mut screen = PromptScreen::new(true);
        screen.fill_from_draft(
            &crate::writer::SongDraft {
                style: "warm pop".into(),
                bpm: Some(128),
                key: Some("A minor".into()),
                metre: Some(4),
                ..Default::default()
            },
            true,
        );
        assert_eq!(screen.caption, "warm pop");
        assert!(screen.draft_bpm.is_empty());
        assert!(screen.draft_key.is_empty());
        assert!(screen.draft_metre.is_empty());
        let Primary::Submit(request) = screen.primary_action() else {
            panic!("expected submit");
        };
        assert_eq!(request.bpm, None);
        assert_eq!(request.key, None);
        assert_eq!(request.metre, None);
    }

    #[test]
    fn the_first_screen_starts_on_an_empty_caption() {
        let screen = PromptScreen::new(false);
        assert!(screen.caption.is_empty());
        assert!(!screen.lyrics_open);
        assert_eq!(screen.primary_label(), CopyKey::Generate);
        assert!(screen.submitted.is_none());
        assert!(screen.ribbon_head().is_none());
    }

    #[test]
    fn lyrics_stay_closed_until_opened_and_empty_lyrics_are_instrumental() {
        let mut screen = PromptScreen::new(true);
        screen.insert("piano in a large room");
        screen.primary_action();
        let song = screen.submitted.clone().unwrap();
        assert!(is_instrumental(&song));
        assert!(!screen.lyrics_open);

        assert!(matches!(screen.primary_action(), Primary::Stop));
        assert!(screen.submitted.is_none());
        screen.open_lyrics();
        screen.insert("[Verse]\nquiet");
        let Primary::Submit(song) = screen.primary_action() else {
            panic!("expected a submit");
        };
        assert!(!is_instrumental(&song));
        assert_eq!(screen.primary_label(), CopyKey::Stop);
    }

    #[test]
    fn idea_keeps_a_lyric_draft_off_the_request_and_the_library() {
        let mut screen = PromptScreen::new(true);
        screen.apply(&ready(true));
        screen.insert("a quiet guitar");
        screen.open_lyrics();
        screen.insert("[Verse]\nhello");
        screen.set_publish_lyrics(false);
        match screen.primary_action() {
            Primary::Submit(request) => assert!(is_instrumental(&request)),
            other => panic!("{other:?}"),
        }
        screen.apply(&WorkerEvent::Stopped);
        screen.archive_current(&[0.25]);
        let stored = screen.library().songs().last().expect("archived");
        assert!(stored.lyrics.is_empty());
        assert_eq!(screen.lyrics, "[Verse]\nhello");
        screen.focus(Field::Caption);
        assert_eq!(screen.replace_focused(1, 1, "X"), 2);
        assert!(screen.caption.starts_with("aX"));
    }

    #[test]
    fn generate_with_no_worker_names_that_and_does_not_submit() {
        let mut screen = PromptScreen::new(false);
        screen.insert("a song");
        assert!(matches!(screen.primary_action(), Primary::Idle));
        assert_eq!(screen.notice, Some(CopyKey::WorkerAbsent));
        assert!(screen.has_pending());
        assert!(screen.submitted.is_none());
        screen.apply(&ready(true));
        assert!(screen.take_ready_submit().is_some());
        assert!(screen.submitted.is_some());
    }

    #[test]
    fn a_blank_caption_does_not_submit() {
        let mut screen = PromptScreen::new(true);
        screen.apply(&ready(true));
        assert!(matches!(screen.primary_action(), Primary::Idle));
        let key = screen.notice.expect("empty caption is named");
        let english = t(Locale::En, key);
        let chinese = t(Locale::ZhHans, key);
        assert!(!english.is_empty());
        assert!(!chinese.is_empty());
        assert_ne!(english, chinese);
        assert!(screen.submitted.is_none());
        assert_eq!(screen.primary_label(), CopyKey::Generate);
    }

    #[test]
    fn a_missing_model_is_named_before_generate_and_generate_does_not_start_a_song() {
        let mut screen = PromptScreen::new(false);
        screen.apply(&ready(false));
        assert_eq!(screen.notice, Some(CopyKey::WeightsMissing));
        assert!(screen.engine_line.is_none());
        screen.insert("a quiet guitar");
        assert!(matches!(screen.primary_action(), Primary::Idle));
        assert_eq!(screen.notice, Some(CopyKey::WeightsMissing));
        assert!(screen.has_pending());
        assert!(screen.submitted.is_none());
        assert_eq!(screen.primary_label(), CopyKey::Generate);
        assert_eq!(screen.committed_sample_frames(), 0);
    }

    #[test]
    fn a_partial_download_is_named_and_generate_does_not_start_a_song() {
        let mut screen = PromptScreen::new(false);
        screen.apply(&WorkerEvent::Weights {
            total_bytes: 0,
            present_bytes: 5_u64 << 30,
        });
        screen.apply(&ready(false));
        assert_eq!(screen.notice, Some(CopyKey::WeightsDownloading));
        assert_eq!(screen.engine_line, Some(CopyKey::InferenceMlx));
        assert_eq!(screen.download_line().as_deref(), Some("5.0 GiB"));
        assert!(screen.download_fraction().is_none());
        screen.apply(&WorkerEvent::Weights {
            total_bytes: 12_u64 << 30,
            present_bytes: 5_u64 << 30,
        });
        assert!(screen.downloading());
        assert_eq!(screen.download_line().as_deref(), Some("5.0 / 12.0 GiB"));
        let fraction = screen.download_fraction().unwrap();
        assert!(fraction > 0.0 && fraction < 1.0, "{fraction}");
        assert!((fraction - (5.0 / 12.0)).abs() < 1e-5, "{fraction}");
        let mark = screen.download_mark().unwrap();
        let painted: u32 = mark.trim_end_matches('%').parse().unwrap();
        assert!((1..100).contains(&painted), "{mark}");
        assert!((painted as f32 - fraction * 100.0).abs() < 0.6);
        screen.insert("a quiet guitar");
        assert!(matches!(screen.primary_action(), Primary::Idle));
        assert!(screen.has_pending());
        assert!(screen.submitted.is_none());
        assert_eq!(screen.primary_label(), CopyKey::Generate);
        assert_eq!(screen.committed_sample_frames(), 0);
        screen.apply(&WorkerEvent::Weights {
            total_bytes: 12_u64 << 30,
            present_bytes: 12_u64 << 30,
        });
        assert!(!screen.downloading());
        assert!(screen.download_line().is_none());
        assert!(screen.download_fraction().is_none());
        assert!(screen.download_mark().is_none());
        assert!(screen.notice.is_none());
        assert_eq!(screen.engine_line, Some(CopyKey::InferenceMlx));
        let request = screen.take_ready_submit().expect("pending handoff");
        assert_eq!(request.caption, "a quiet guitar");
        assert!(screen.submitted.is_some());
        assert_eq!(screen.primary_label(), CopyKey::Stop);
        assert_eq!(screen.committed_sample_frames(), 0);
    }

    #[test]
    fn overrides_and_an_edited_score_go_out_on_the_next_request() {
        let mut screen = PromptScreen::new(true);
        screen.apply(&ready(true));
        screen.insert("a quiet guitar");
        screen.apply(&WorkerEvent::Score {
            abc: "X:1\nK:C\nC D | E F |".into(),
        });
        screen.focus(Field::Bpm);
        screen.insert("118");
        screen.focus(Field::Key);
        screen.insert("A minor");
        screen.focus(Field::Metre);
        screen.insert("6");
        screen.focus(Field::Duration);
        screen.insert("90");
        screen.focus(Field::Seed);
        screen.insert("42");
        screen.focus(Field::Score);
        screen.insert(" G2 |");
        match screen.primary_action() {
            Primary::Submit(request) => {
                assert_eq!(request.caption, "a quiet guitar");
                assert_eq!(request.bpm, Some(118));
                assert_eq!(request.key.as_deref(), Some("A minor"));
                assert_eq!(request.metre, Some(6));
                assert_eq!(request.duration_seconds, Some(90));
                assert_eq!(request.seed, Some(42));
                let score = request.score.expect("edited score");
                assert!(score.contains("G2 |"), "{score}");
                assert!(score.contains("C D |"), "{score}");
            }
            other => panic!("{other:?}"),
        }
        assert_eq!(screen.primary_label(), CopyKey::Stop);
    }

    #[test]
    fn redo_keeps_the_prefix_and_leaves_the_original() {
        let mut screen = PromptScreen::new(true);
        screen.apply(&ready(true));
        screen.insert("a quiet guitar");
        let abc = "X:1\nK:C\nC D | E F | G A |";
        screen.apply(&WorkerEvent::Score { abc: abc.into() });
        screen.apply(&WorkerEvent::Plan {
            bpm: 120,
            key: "C major".into(),
            metre: 4,
            duration_seconds: 30,
            language: "en".into(),
        });
        let audio = [0.25_f32, -0.5, 0.125, 0.75];
        let original = screen.archive_current(&audio).unwrap();
        let stored = screen.library().get(original).unwrap().abc.clone();
        let exported = screen.export_latest().unwrap();
        assert_eq!(exported.score.as_deref(), Some(abc));
        assert!(exported.notice.is_none());
        let sample = 0.25_f32.to_le_bytes();
        assert!(
            exported
                .audio_wav
                .windows(sample.len())
                .any(|window| window == sample),
            "export dropped the committed sample"
        );
        let request = screen.redo_from_bar(&audio).unwrap();
        assert_eq!(screen.library().get(original).unwrap().abc, stored);
        assert_eq!(stored.as_deref(), Some(abc));
        let prefix = request.score.unwrap();
        assert!(prefix.contains("C D |"), "{prefix}");
        assert!(!prefix.contains("E F"), "{prefix}");
        assert_eq!(screen.library().songs().len(), 1);
        assert_eq!(screen.primary_label(), CopyKey::Stop);
    }

    #[test]
    fn a_stopped_song_exports_its_committed_audio_and_a_scoreless_cover_does_not_transcribe() {
        let mut screen = PromptScreen::new(true);
        screen.apply(&ready(true));
        screen.insert("a quiet guitar");
        let _ = screen.primary_action();
        screen.apply(&WorkerEvent::Window {
            committed_sample_frames: 2,
        });
        let frames = screen.committed_sample_frames();
        assert!(screen.ribbon_head().unwrap() > 0.0);
        assert!(matches!(screen.primary_action(), Primary::Stop));
        assert_eq!(screen.committed_sample_frames(), frames);
        screen.apply(&WorkerEvent::Stopped);
        assert!(screen.submitted.is_none());
        assert_eq!(screen.primary_label(), CopyKey::Generate);
        let audio = [0.25_f32, -0.5, 0.125, 0.75];
        screen.archive_current(&audio);
        let exported = screen.export_latest().unwrap();
        let sample_bytes: Vec<u8> = audio
            .iter()
            .flat_map(|sample| sample.to_le_bytes())
            .collect();
        assert!(
            exported
                .audio_wav
                .windows(sample_bytes.len())
                .any(|window| window == sample_bytes.as_slice()),
            "export dropped the committed samples"
        );
        assert_eq!(exported.notice, Some(CopyKey::ExportAudioOnly));
        assert!(exported.score.is_none());
        let before = screen.library().songs().last().unwrap().audio.clone();
        let err = screen.cover_latest().unwrap_err();
        assert_eq!(err, CopyKey::CoverNeedsSheetsage);
        assert_ne!(t(Locale::En, err), t(Locale::ZhHans, err));
        assert!(!t(Locale::En, err).is_empty());
        assert_eq!(screen.library().songs().last().unwrap().audio, before);
        assert!(screen.library().songs().last().unwrap().abc.is_none());
    }

    #[test]
    fn a_plan_and_a_window_become_the_line_and_the_ribbon() {
        let mut screen = PromptScreen::new(true);
        screen.apply(&ready(true));
        assert_eq!(screen.engine_line, Some(CopyKey::InferenceMlx));
        screen.insert("piano");
        assert!(matches!(screen.primary_action(), Primary::Submit(_)));
        screen.apply(&WorkerEvent::Plan {
            bpm: 90,
            key: "D minor".into(),
            metre: 6,
            duration_seconds: 65,
            language: "en".into(),
        });
        assert_eq!(
            screen.plan_text().as_deref(),
            Some("90 · D minor · 6/8 · 1:05")
        );
        screen.apply(&WorkerEvent::Score {
            abc: "X:1\nK:Dmin".into(),
        });
        assert_eq!(screen.score.as_deref(), Some("X:1\nK:Dmin"));
        screen.apply(&WorkerEvent::Window {
            committed_sample_frames: 48_000,
        });
        let head = screen.ribbon_head().unwrap();
        assert!((head - (1.0 / 65.0)).abs() < 0.0001);
        assert!(screen.playing_partial());
        screen.apply(&WorkerEvent::Done { seconds: 65.0 });
        assert!(screen.submitted.is_none());
        assert!(!screen.playing_partial());
        assert!(screen.ribbon_head().is_some());
    }

    #[test]
    fn a_runtime_failure_names_the_service_and_stop_keeps_committed_audio() {
        let mut screen = PromptScreen::new(true);
        screen.insert("piano");
        let _ = screen.primary_action();
        screen.apply(&WorkerEvent::Window {
            committed_sample_frames: 100,
        });
        screen.apply(&WorkerEvent::Failed {
            reason: FailReason::Runtime,
        });
        assert_eq!(screen.notice, Some(CopyKey::ServiceDidNotStart));
        assert!(screen.submitted.is_none());
        assert_eq!(screen.committed_sample_frames(), 100);
    }

    #[test]
    fn detach_names_the_missing_process() {
        let mut screen = PromptScreen::new(true);
        screen.insert("a song");
        let _ = screen.primary_action();
        screen.detach();
        assert!(!screen.worker_connected);
        assert!(screen.submitted.is_none());
        assert_eq!(screen.notice, Some(CopyKey::WorkerAbsent));
    }

    #[test]
    fn four_four_is_the_metre_line_unless_the_bar_has_six_beats() {
        assert_eq!(
            format_plan(&PlanLine {
                bpm: 118,
                key: "A major".into(),
                metre: 4,
                duration_seconds: 150,
                language: "en".into(),
            }),
            "118 · A major · 4/4 · 2:30"
        );
        assert_eq!(ribbon_fraction(0, 65), 0.0);
        assert_eq!(ribbon_fraction(48_000, 1), 1.0);
    }
}
