//! What the window is allowed to do with a song: build the request and hand it
//! to another process. This module does not render audio and does not load a model.

use crate::request::{prepare, RequestError, SongRequest};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HandOffError {
    EmptyCaption,
    /// Generate was asked and no inference process is attached.
    NoWorker,
}

/// Build the novice request and refuse to pretend a worker exists.
pub fn hand_off(
    caption: &str,
    lyrics: &str,
    worker_connected: bool,
) -> Result<SongRequest, HandOffError> {
    let request = prepare(caption, lyrics, None).map_err(|error| match error {
        RequestError::EmptyCaption => HandOffError::EmptyCaption,
    })?;
    if !worker_connected {
        return Err(HandOffError::NoWorker);
    }
    Ok(request)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::request::is_instrumental;

    #[test]
    fn generate_without_a_worker_does_not_produce_a_song() {
        let error = hand_off("a quiet guitar", "", false).unwrap_err();
        assert_eq!(error, HandOffError::NoWorker);
    }

    #[test]
    fn a_connected_worker_receives_an_instrumental_when_lyrics_are_empty() {
        let request = hand_off("a quiet guitar", "  ", true).unwrap();
        assert!(is_instrumental(&request));
        assert_eq!(request.caption, "a quiet guitar");
        assert!(request.write_score);
    }

    #[test]
    fn a_blank_caption_never_reaches_the_worker() {
        assert_eq!(
            hand_off("   ", "words", true),
            Err(HandOffError::EmptyCaption)
        );
    }
}
