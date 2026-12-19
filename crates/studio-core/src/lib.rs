//! The part of Music Studio that is not the window and not the model.
//!
//! The GPUI process calls into this crate to build a song request and to look
//! up interface copy. It does not run MLX, PyTorch, vLLM, nanovllm, llama.cpp,
//! or ggml. Engine choice is a pure function of the machine class, for the
//! inference process to apply.

mod agent;
mod catalog;
mod engine;
mod handoff;
mod prompt;
mod protocol;
mod request;
mod ring;
mod song;
mod writer;

pub use agent::Agent;
pub use catalog::{direction, suggestions, locale_from_lang, t, CopyKey, Direction, Locale};
pub use engine::{
    engine_for, machine_from_probe, music_token_rate, AudioPath, Draft, Engine, LanguageModel,
    Machine,
};
pub use handoff::{hand_off, HandOffError};
pub use prompt::{format_download, Field, PlanLine, Primary, PromptScreen};
pub use protocol::{FailReason, WorkerCommand, WorkerEvent, WriterFail, WriterStatus};
pub use request::{
    clamp_duration, first_window_seconds, is_instrumental, model_prompt, prepare, RequestError,
    SongRequest, FIRST_WINDOW_FRAMES, LATENT_CHANNELS, LATENT_FPS, MAX_DURATION_SECONDS,
    MUSIC_TOKENS_PER_SECOND, SAMPLE_RATE_HZ, WINDOW_NEW_FRAMES, WINDOW_OVERLAP_FRAMES,
};
pub use ring::PcmRing;
pub use song::{
    cover_score, default_library_dir, encode_wav, export_song, keep_through_bar, ExportFile,
    Library, SongRecord,
};
pub use writer::{
    draft_text, finish as finish_draft, finish_for, intent, key_spelling,
    messages as writer_messages, needs_rewrite, parse_draft,
    pick_reference, sings, with_reference, ChatMessage, Reference, SongDraft, Turn, CONTRACT_CHARS,
    SYSTEM_PROMPT, TRAINING_LANGUAGES,
};
