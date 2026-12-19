//! Newline-delimited JSON between the window and the inference process.
//!
//! The window writes commands. The inference process writes events and the PCM
//! ring. Neither message carries samples.

use serde::{Deserialize, Serialize};

use crate::engine::{AudioPath, Draft, LanguageModel};
use crate::request::SongRequest;
use crate::writer::ChatMessage;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum WorkerCommand {
    Generate { request: SongRequest },
    Stop,
    /// Ask the lyric writer for a draft. The last message is the person's request.
    Write { messages: Vec<ChatMessage> },
    /// Drop the draft being written. A song being generated is not affected.
    StopWriting,
    /// Download and load the lyric writer now, so the first request does not wait for it.
    WarmWriter,
    Shutdown,
}

/// Where the lyric writer is before it can answer.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum WriterStatus {
    /// Background preparation ended without leaving a loaded writer.
    Idle,
    /// Model files arriving on disk. `total_bytes` is 0 until known.
    Downloading { present_bytes: u64, total_bytes: u64 },
    /// Files present, the model is loading into memory.
    Loading,
    Ready,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WriterFail {
    /// No MLX runtime and no configured writer address.
    Unavailable,
    Download,
    /// The writer process did not come up, or stopped answering.
    Runtime,
    /// The answer had no usable draft.
    Empty,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FailReason {
    Weights,
    Runtime,
    Other,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum WorkerEvent {
    Ready {
        language_model: LanguageModel,
        audio: AudioPath,
        draft: Draft,
        weights: bool,
        ring: String,
    },
    Plan {
        bpm: u32,
        key: String,
        metre: u8,
        duration_seconds: u32,
        language: String,
    },
    Score {
        abc: String,
    },
    Window {
        committed_sample_frames: u64,
    },
    /// Bytes of the weights on disk. `total_bytes` is 0 until the planned size is known.
    Weights {
        total_bytes: u64,
        present_bytes: u64,
    },
    Done {
        seconds: f64,
    },
    Stopped,
    Failed {
        reason: FailReason,
    },
    Writer {
        status: WriterStatus,
    },
    /// The draft so far, in full. Sent as it streams.
    Drafting {
        text: String,
    },
    /// The finished draft.
    Drafted {
        text: String,
    },
    DraftFailed {
        reason: WriterFail,
    },
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::Draft;
    use crate::request::prepare;

    #[test]
    fn a_command_and_an_event_round_trip_as_one_json_object() {
        let request = prepare("quiet piano", "", None).unwrap();
        let command = WorkerCommand::Generate { request };
        let line = serde_json::to_string(&command).unwrap();
        assert!(line.contains("\"op\":\"generate\""));
        let parsed: WorkerCommand = serde_json::from_str(&line).unwrap();
        assert_eq!(parsed, command);

        let event = WorkerEvent::Ready {
            language_model: LanguageModel::Mlx,
            audio: AudioPath::Mlx,
            draft: Draft::On,
            weights: false,
            ring: "/tmp/song.pcm".into(),
        };
        let line = serde_json::to_string(&event).unwrap();
        let parsed: WorkerEvent = serde_json::from_str(&line).unwrap();
        assert_eq!(parsed, event);

        let failed = WorkerEvent::Failed {
            reason: FailReason::Weights,
        };
        let line = serde_json::to_string(&failed).unwrap();
        assert!(line.contains("\"reason\":\"weights\""));
        assert_eq!(serde_json::from_str::<WorkerEvent>(&line).unwrap(), failed);
    }

    #[test]
    fn writer_messages_round_trip() {
        let command = WorkerCommand::Write {
            messages: crate::writer::messages(&[], "a birthday song", None),
        };
        let line = serde_json::to_string(&command).unwrap();
        assert!(line.contains("\"op\":\"write\""));
        assert_eq!(serde_json::from_str::<WorkerCommand>(&line).unwrap(), command);
        let status = WorkerEvent::Writer {
            status: WriterStatus::Downloading {
                present_bytes: 1,
                total_bytes: 2,
            },
        };
        let line = serde_json::to_string(&status).unwrap();
        assert!(line.contains("\"state\":\"downloading\""));
        assert_eq!(serde_json::from_str::<WorkerEvent>(&line).unwrap(), status);
    }
}
