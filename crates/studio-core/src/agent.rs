//! The simple way in: a person says what song they want, the lyric writer
//! drafts a title, a style, and lyrics, and the song is generated from that
//! draft at once. Asking again changes the draft, and makes a new song.
//!
//! This is the conversation and its state. The window draws it, and the
//! inference process runs the writer.

use crate::protocol::{WorkerEvent, WriterFail, WriterStatus};
use crate::writer::{draft_text, finish_for, messages, parse_draft, ChatMessage, SongDraft, Turn};

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Agent {
    /// Finished exchanges, oldest first.
    history: Vec<Turn>,
    /// The request being answered, and the draft so far.
    current: Option<Turn>,
    /// Set when the last open request failed, so the window can put it back in the box.
    failed_request: Option<String>,
    /// The writer's state before it can answer. `None` once it has answered or when unknown.
    pub writer: Option<WriterStatus>,
    pub failed: Option<WriterFail>,
}

impl Agent {
    pub fn new() -> Self {
        Self::default()
    }

    /// Start a draft for `request`. The returned messages go to the writer.
    /// A blank request is not sent.
    pub fn ask(&mut self, request: &str) -> Option<Vec<ChatMessage>> {
        let request = request.trim();
        if request.is_empty() {
            return None;
        }
        // A draft still streaming is dropped, not kept as history.
        self.current = None;
        // The inference process adds the closest built-in example, which it can read.
        let sent = messages(&self.history, request, None);
        self.current = Some(Turn {
            request: request.to_string(),
            draft: String::new(),
        });
        self.failed = None;
        self.failed_request = None;
        Some(sent)
    }

    /// Fold in a writer event. A finished draft is returned, ready to become a song.
    pub fn apply(&mut self, event: &WorkerEvent) -> Option<SongDraft> {
        match event {
            WorkerEvent::Writer { status } => {
                self.writer = match status {
                    WriterStatus::Idle | WriterStatus::Ready => None,
                    _ => Some(*status),
                };
                None
            }
            WorkerEvent::Drafting { text } => {
                if let Some(turn) = self.current.as_mut() {
                    turn.draft = text.clone();
                    self.writer = None;
                }
                None
            }
            WorkerEvent::Drafted { text } => {
                let mut turn = self.current.take()?;
                self.writer = None;
                let Some(draft) = finish_for(&turn.request, parse_draft(text)) else {
                    self.failed = Some(WriterFail::Empty);
                    return None;
                };
                // The conversation keeps the draft as it was sent, so the writer sees its own fields.
                turn.draft = draft_text(&draft);
                self.history.push(turn);
                Some(draft)
            }
            WorkerEvent::DraftFailed { reason } => {
                self.writer = None;
                if let Some(turn) = self.current.take() {
                    self.failed = Some(*reason);
                    self.failed_request = Some(turn.request);
                }
                None
            }
            _ => None,
        }
    }

    /// Drop the draft being written.
    pub fn cancel(&mut self) {
        self.current = None;
        self.failed_request = None;
        self.failed = None;
    }

    pub fn failed_request(&self) -> Option<&str> {
        self.failed_request.as_deref()
    }

    pub fn writing(&self) -> bool {
        self.current.is_some()
    }

    /// The request on screen: the one being answered, or the last one answered.
    pub fn request(&self) -> Option<&str> {
        self.failed_request
            .as_deref()
            .or_else(|| {
                self.current
                    .as_ref()
                    .or(self.history.last())
                    .map(|turn| turn.request.as_str())
            })
            .filter(|request| !request.is_empty())
    }

    /// The draft on screen, complete or still arriving.
    pub fn draft(&self) -> Option<SongDraft> {
        let turn = self.current.as_ref().or(self.history.last())?;
        if turn.draft.is_empty() {
            return None;
        }
        Some(parse_draft(&turn.draft))
    }

    /// The draft still streaming, when there is one.
    pub fn streaming(&self) -> Option<SongDraft> {
        let turn = self.current.as_ref()?;
        (!turn.draft.is_empty()).then(|| parse_draft(&turn.draft))
    }

    pub fn has_conversation(&self) -> bool {
        self.current.is_some() || !self.history.is_empty()
    }

    /// Continue from a song that already exists, so the next request changes it.
    pub fn resume_from(&mut self, song: &SongDraft) {
        self.history = vec![Turn {
            request: String::new(),
            draft: draft_text(song),
        }];
        self.current = None;
        self.failed = None;
    }

    pub fn reset(&mut self) {
        self.history.clear();
        self.current = None;
        self.failed = None;
        self.failed_request = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DRAFT: &str = "TITLE: Rain\nSTYLE: lo-fi piano, instrumental\nLANGUAGE: zxx\nBPM: 72\nMETRE: 4\nKEY: A minor\nLENGTH: 120\nLYRICS:\n[Intro - Piano]";

    #[test]
    fn a_request_streams_into_a_draft_and_then_a_song() {
        let mut agent = Agent::new();
        assert!(agent.ask("   ").is_none());
        let sent = agent.ask("rainy night piano").unwrap();
        assert_eq!(sent.last().unwrap().content, "rainy night piano");
        assert!(agent.writing());
        assert!(agent.draft().is_none());

        agent.apply(&WorkerEvent::Drafting {
            text: "TITLE: Rain\n".into(),
        });
        assert_eq!(agent.draft().unwrap().title, "Rain");

        let song = agent
            .apply(&WorkerEvent::Drafted { text: DRAFT.into() })
            .unwrap();
        assert_eq!(song.style, "lo-fi piano, instrumental");
        assert_eq!(song.key.as_deref(), Some("A minor"));
        assert_eq!(song.bpm, Some(72));
        assert!(!agent.writing());
        assert_eq!(agent.request(), Some("rainy night piano"));
    }

    #[test]
    fn asking_again_sends_the_previous_draft_as_context() {
        let mut agent = Agent::new();
        agent.ask("rainy night piano");
        agent.apply(&WorkerEvent::Drafted { text: DRAFT.into() });
        let sent = agent.ask("happier").unwrap();
        let roles: Vec<&str> = sent.iter().map(|m| m.role.as_str()).collect();
        assert_eq!(roles, ["system", "user", "assistant", "user"]);
        assert!(sent[2].content.starts_with("TITLE: Rain\nSTYLE: lo-fi piano"));
        assert!(sent[2].content.contains("KEY: A minor"));
    }

    #[test]
    fn a_failure_ends_the_request_and_is_kept_to_show() {
        let mut agent = Agent::new();
        agent.ask("a song");
        agent.apply(&WorkerEvent::DraftFailed {
            reason: WriterFail::Runtime,
        });
        assert!(!agent.writing());
        assert_eq!(agent.failed, Some(WriterFail::Runtime));
        assert_eq!(agent.request(), Some("a song"));
        agent.ask("a song");
        assert_eq!(agent.failed, None);
    }

    #[test]
    fn a_warm_up_failure_does_not_drop_an_open_request() {
        let mut agent = Agent::new();
        assert!(agent
            .apply(&WorkerEvent::DraftFailed {
                reason: WriterFail::Runtime,
            })
            .is_none());
        assert!(agent.failed.is_none());
        assert!(agent.request().is_none());
    }

    #[test]
    fn a_late_draft_after_cancel_is_ignored() {
        let mut agent = Agent::new();
        agent.ask("a song");
        agent.cancel();
        assert!(agent
            .apply(&WorkerEvent::Drafted { text: DRAFT.into() })
            .is_none());
        assert!(!agent.has_conversation());
    }

    #[test]
    fn a_library_song_can_be_changed_by_asking() {
        let mut agent = Agent::new();
        agent.resume_from(&SongDraft {
            title: "Blue".into(),
            style: "cool jazz".into(),
            lyrics: "[Verse]\nla".into(),
            duration_seconds: Some(120),
            ..Default::default()
        });
        assert_eq!(agent.draft().unwrap().title, "Blue");
        assert_eq!(agent.request(), None);
        let sent = agent.ask("slower").unwrap();
        assert_eq!(sent.len(), 4);
    }

    #[test]
    fn writer_status_clears_when_ready() {
        let mut agent = Agent::new();
        agent.apply(&WorkerEvent::Writer {
            status: WriterStatus::Loading,
        });
        assert_eq!(agent.writer, Some(WriterStatus::Loading));
        agent.apply(&WorkerEvent::Writer {
            status: WriterStatus::Ready,
        });
        assert_eq!(agent.writer, None);
    }

    #[test]
    fn a_draft_with_nothing_to_sing_or_play_fails_as_empty() {
        let mut agent = Agent::new();
        agent.ask("a song");
        assert!(agent
            .apply(&WorkerEvent::Drafted {
                text: "Sorry, I can't help.".into()
            })
            .is_none());
        assert_eq!(agent.failed, Some(WriterFail::Empty));
    }
}
