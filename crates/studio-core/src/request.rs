//! The request the window hands to the inference process.
//!
//! Empty lyrics are instrumental. Duration above ten minutes counts as ten
//! minutes. The prompt text is the language model's caption/lyric contract.

use serde::{Deserialize, Serialize};

/// 25 music tokens for each second of audio.
pub const MUSIC_TOKENS_PER_SECOND: u32 = 25;
/// Flow-matching DiT latent width.
pub const LATENT_CHANNELS: u32 = 128;
/// Latent frames per second. Matches the music-token rate.
pub const LATENT_FPS: u32 = 25;
pub const SAMPLE_RATE_HZ: u32 = 48_000;
/// First rendered window. Playback can start here.
pub const FIRST_WINDOW_FRAMES: u32 = 768;
/// Frames of the previous window rendered again so the next window continues it.
pub const WINDOW_OVERLAP_FRAMES: u32 = 256;
/// New frames each window after the first.
pub const WINDOW_NEW_FRAMES: u32 = 512;
/// About ten minutes. Longer requests count as this.
pub const MAX_DURATION_SECONDS: u32 = 600;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SongRequest {
    pub caption: String,
    /// Already line-stripped. Empty means instrumental.
    pub lyrics: String,
    pub duration_seconds: Option<u32>,
    pub bpm: Option<u32>,
    pub key: Option<String>,
    pub metre: Option<u8>,
    pub seed: Option<u64>,
    /// ABC to follow, when the person edited a score or is making a cover.
    pub score: Option<String>,
    pub write_score: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RequestError {
    EmptyCaption,
}

pub fn clamp_duration(seconds: u32) -> u32 {
    seconds.min(MAX_DURATION_SECONDS)
}

pub fn first_window_seconds() -> f64 {
    f64::from(FIRST_WINDOW_FRAMES) / f64::from(LATENT_FPS)
}

pub fn is_instrumental(request: &SongRequest) -> bool {
    request.lyrics.is_empty()
}

/// Strip each lyric line, drop lines that become empty, and keep the rest.
pub fn normalize_lyrics(lyrics: &str) -> String {
    lyrics
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .collect::<Vec<_>>()
        .join("\n")
}

pub fn prepare(
    caption: &str,
    lyrics: &str,
    duration_seconds: Option<u32>,
) -> Result<SongRequest, RequestError> {
    let caption = caption.trim().to_string();
    if caption.is_empty() {
        return Err(RequestError::EmptyCaption);
    }
    Ok(SongRequest {
        caption,
        lyrics: normalize_lyrics(lyrics),
        duration_seconds: duration_seconds.map(clamp_duration),
        bpm: None,
        key: None,
        metre: None,
        seed: None,
        score: None,
        write_score: true,
    })
}

/// The text the language model reads. Not a different prompt shape.
pub fn model_prompt(request: &SongRequest) -> String {
    format!(
        "# Caption\n{}\n\n# Lyric\n{}\n",
        request.caption, request.lyrics
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_lyrics_are_instrumental_and_still_a_song() {
        let request = prepare("soft piano, night", "   \n  ", None).unwrap();
        assert!(is_instrumental(&request));
        assert_eq!(
            model_prompt(&request),
            "# Caption\nsoft piano, night\n\n# Lyric\n\n"
        );
    }

    #[test]
    fn lyrics_keep_section_lines_and_lose_surrounding_spaces() {
        let request = prepare(
            "synth pop",
            "  [Verse]  \n  Neon on the water  \n\n  [Chorus]  \n",
            None,
        )
        .unwrap();
        assert!(!is_instrumental(&request));
        assert_eq!(request.lyrics, "[Verse]\nNeon on the water\n[Chorus]");
    }

    #[test]
    fn a_blank_caption_is_not_a_request() {
        assert_eq!(
            prepare("  ", "hello", None),
            Err(RequestError::EmptyCaption)
        );
    }

    #[test]
    fn duration_above_ten_minutes_counts_as_ten_minutes() {
        let request = prepare("a song", "", Some(900)).unwrap();
        assert_eq!(request.duration_seconds, Some(MAX_DURATION_SECONDS));
        assert_eq!(clamp_duration(30), 30);
    }

    #[test]
    fn the_first_window_is_768_frames_at_25_fps() {
        assert_eq!(FIRST_WINDOW_FRAMES, 768);
        assert_eq!(LATENT_CHANNELS, 128);
        assert_eq!(LATENT_FPS, 25);
        assert_eq!(SAMPLE_RATE_HZ, 48_000);
        assert_eq!(MUSIC_TOKENS_PER_SECOND, 25);
        assert!((first_window_seconds() - 30.72).abs() < f64::EPSILON);
        assert_eq!(WINDOW_OVERLAP_FRAMES, 256);
        assert_eq!(WINDOW_NEW_FRAMES, 512);
    }
}
