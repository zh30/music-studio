//! One local song: the caption, the plan, the score, and the audio already committed.
//!
//! Redo reads this record and does not rewrite it. Export reads it. Nothing here
//! transcribes audio or starts a model.

use std::fs;
use std::io;
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::catalog::CopyKey;
use crate::prompt::PlanLine;
use crate::request::SAMPLE_RATE_HZ;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SongRecord {
    pub id: u64,
    /// Written by the lyric writer. Songs made in the professional view have none.
    #[serde(default)]
    pub title: Option<String>,
    pub caption: String,
    pub lyrics: String,
    pub plan: Option<PlanLine>,
    pub seed: Option<u64>,
    pub backend: String,
    pub precision: String,
    pub abc: Option<String>,
    /// Interleaved 48 kHz stereo. This is the audio the ring had committed.
    #[serde(default)]
    pub audio: Vec<f32>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Library {
    next_id: u64,
    songs: Vec<SongRecord>,
}

impl Default for Library {
    fn default() -> Self {
        Self::new()
    }
}

impl SongRecord {
    /// What a list shows: the title when there is one, otherwise the caption.
    pub fn name(&self) -> &str {
        self.title
            .as_deref()
            .map(str::trim)
            .filter(|title| !title.is_empty())
            .unwrap_or(&self.caption)
    }
}

impl Library {
    pub fn new() -> Self {
        Self {
            next_id: 1,
            songs: Vec::new(),
        }
    }

    pub fn songs(&self) -> &[SongRecord] {
        &self.songs
    }

    pub fn get(&self, id: u64) -> Option<&SongRecord> {
        self.songs.iter().find(|song| song.id == id)
    }

    /// Append a song. An existing id is left untouched.
    pub fn insert(&mut self, mut song: SongRecord) -> u64 {
        if song.id != 0 && self.get(song.id).is_some() {
            return song.id;
        }
        song.id = self.next_id;
        self.next_id = self.next_id.saturating_add(1);
        let id = song.id;
        self.songs.push(song);
        id
    }

    pub fn save(&self, dir: &Path) -> io::Result<()> {
        fs::create_dir_all(dir)?;
        let audio_dir = dir.join("audio");
        fs::create_dir_all(&audio_dir)?;
        for song in &self.songs {
            let mut bytes = Vec::with_capacity(song.audio.len() * 4);
            for sample in &song.audio {
                bytes.extend_from_slice(&sample.to_le_bytes());
            }
            fs::write(audio_dir.join(format!("{}.f32", song.id)), bytes)?;
        }
        let file = LibraryFile {
            next_id: self.next_id,
            songs: self
                .songs
                .iter()
                .map(|song| SongMeta {
                    id: song.id,
                    title: song.title.clone(),
                    caption: song.caption.clone(),
                    lyrics: song.lyrics.clone(),
                    plan: song.plan.clone(),
                    seed: song.seed,
                    backend: song.backend.clone(),
                    precision: song.precision.clone(),
                    abc: song.abc.clone(),
                })
                .collect(),
        };
        let text = serde_json::to_vec_pretty(&file)
            .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))?;
        fs::write(dir.join("songs.json"), text)
    }

    pub fn load(dir: &Path) -> io::Result<Self> {
        let text = fs::read(dir.join("songs.json"))?;
        let file: LibraryFile = serde_json::from_slice(&text)
            .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))?;
        let mut songs = Vec::with_capacity(file.songs.len());
        for meta in file.songs {
            let bytes =
                fs::read(dir.join("audio").join(format!("{}.f32", meta.id))).unwrap_or_default();
            let audio = bytes
                .chunks_exact(4)
                .map(|chunk| f32::from_le_bytes(chunk.try_into().unwrap()))
                .collect();
            songs.push(SongRecord {
                id: meta.id,
                title: meta.title,
                caption: meta.caption,
                lyrics: meta.lyrics,
                plan: meta.plan,
                seed: meta.seed,
                backend: meta.backend,
                precision: meta.precision,
                abc: meta.abc,
                audio,
            });
        }
        Ok(Self {
            next_id: file.next_id,
            songs,
        })
    }
}

#[derive(Serialize, Deserialize)]
struct LibraryFile {
    next_id: u64,
    songs: Vec<SongMeta>,
}

#[derive(Serialize, Deserialize)]
struct SongMeta {
    id: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    title: Option<String>,
    caption: String,
    lyrics: String,
    plan: Option<PlanLine>,
    seed: Option<u64>,
    backend: String,
    precision: String,
    abc: Option<String>,
}

pub fn default_library_dir() -> std::path::PathBuf {
    let home = std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| std::path::PathBuf::from("."));
    home.join(".local").join("share").join("music-studio")
}

/// The score through `bar`, counting from 1. Header fields stay. Later bars do not.
pub fn keep_through_bar(abc: &str, bar: u32) -> String {
    let wanted = bar.max(1);
    let mut out = String::new();
    let mut bars = 0u32;
    let mut body = false;
    for line in abc.lines() {
        if !body && header_line(line) {
            out.push_str(line);
            out.push('\n');
            continue;
        }
        body = true;
        for ch in line.chars() {
            out.push(ch);
            if ch == '|' {
                bars += 1;
                if bars >= wanted {
                    return out;
                }
            }
        }
        out.push('\n');
    }
    out
}

fn header_line(line: &str) -> bool {
    let line = line.trim();
    let mut chars = line.chars();
    matches!(
        (chars.next(), chars.next()),
        (Some(name), Some(':')) if name.is_ascii_alphabetic() && !line.contains('|')
    )
}

/// A cover uses the song's score. Audio with no score is not transcribed.
pub fn cover_score(song: &SongRecord) -> Result<&str, CopyKey> {
    match song
        .abc
        .as_deref()
        .map(str::trim)
        .filter(|abc| !abc.is_empty())
    {
        Some(abc) => Ok(abc),
        None => Err(CopyKey::CoverNeedsSheetsage),
    }
}

pub struct ExportFile {
    pub audio_wav: Vec<u8>,
    pub score: Option<String>,
    pub notice: Option<CopyKey>,
}

pub fn export_song(song: &SongRecord) -> ExportFile {
    let score = song
        .abc
        .as_ref()
        .map(|abc| abc.trim())
        .filter(|abc| !abc.is_empty())
        .map(str::to_string);
    ExportFile {
        audio_wav: encode_wav(&song.audio),
        notice: if score.is_none() {
            Some(CopyKey::ExportAudioOnly)
        } else {
            None
        },
        score,
    }
}

/// 48 kHz stereo float WAV. The data chunk is the committed samples.
pub fn encode_wav(interleaved: &[f32]) -> Vec<u8> {
    let data_len = interleaved.len() * 4;
    let mut out = Vec::with_capacity(44 + data_len);
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&((36 + data_len) as u32).to_le_bytes());
    out.extend_from_slice(b"WAVEfmt ");
    out.extend_from_slice(&16u32.to_le_bytes());
    out.extend_from_slice(&3u16.to_le_bytes());
    out.extend_from_slice(&2u16.to_le_bytes());
    out.extend_from_slice(&SAMPLE_RATE_HZ.to_le_bytes());
    out.extend_from_slice(&(SAMPLE_RATE_HZ * 8).to_le_bytes());
    out.extend_from_slice(&8u16.to_le_bytes());
    out.extend_from_slice(&32u16.to_le_bytes());
    out.extend_from_slice(b"data");
    out.extend_from_slice(&(data_len as u32).to_le_bytes());
    for sample in interleaved {
        out.extend_from_slice(&sample.to_le_bytes());
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_stale_song_round_trips_with_its_audio() {
        let mut library = Library::new();
        let id = library.insert(SongRecord {
            id: 0,
            title: None,
            caption: "night piano".into(),
            lyrics: String::new(),
            plan: Some(PlanLine {
                bpm: 80,
                key: "D minor".into(),
                metre: 4,
                duration_seconds: 60,
                language: "en".into(),
            }),
            seed: Some(7),
            backend: "mlx".into(),
            precision: "released".into(),
            abc: Some("X:1\nK:Dmin\nD E |".into()),
            audio: vec![0.25, -0.5],
        });
        let dir = std::env::temp_dir().join(format!("studio-library-{id}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        library.save(&dir).unwrap();
        let loaded = Library::load(&dir).unwrap();
        let song = loaded.get(id).unwrap();
        assert_eq!(song.caption, "night piano");
        assert_eq!(song.seed, Some(7));
        assert_eq!(song.backend, "mlx");
        assert_eq!(song.audio, vec![0.25, -0.5]);
        assert_eq!(song.plan.as_ref().unwrap().key, "D minor");
        let _ = fs::remove_dir_all(&dir);
    }
}
