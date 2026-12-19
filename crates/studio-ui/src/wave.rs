//! The song drawn as bars: one peak per slice of the planned length.
//!
//! Slices past the committed audio have no bar. That gap is the part of the
//! song the model has not written yet.

use studio_core::{PcmRing, SAMPLE_RATE_HZ};

pub const BARS: usize = 160;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Wave {
    /// Peak per slice, 0..=1. Shorter than `BARS` while the song is being written.
    pub peaks: Vec<f32>,
    /// Frames the full song spans: the plan's length, or the audio when longer.
    pub total_frames: u64,
}

impl Wave {
    pub fn slice_frames(&self) -> u64 {
        (self.total_frames / BARS as u64).max(1)
    }

    pub fn from_samples(interleaved: &[f32], planned_seconds: Option<u32>) -> Self {
        let frames = (interleaved.len() / 2) as u64;
        let total_frames = total(frames, planned_seconds);
        let mut wave = Self {
            peaks: Vec::new(),
            total_frames,
        };
        let slice = wave.slice_frames();
        let mut start = 0u64;
        while start < frames && wave.peaks.len() < BARS {
            let end = (start + slice).min(frames);
            let mut peak = 0.0f32;
            for index in start..end {
                let at = index as usize * 2;
                peak = peak
                    .max(interleaved[at].abs())
                    .max(interleaved[at + 1].abs());
            }
            wave.peaks.push(peak.min(1.0));
            start = end;
        }
        wave.normalize();
        wave
    }

    /// Recompute from the ring. Earlier slices are redone because a later window
    /// rewrites the frames that overlap the previous one.
    pub fn refresh_live(&mut self, ring: &PcmRing, raw: &mut Vec<f32>, planned_seconds: Option<u32>) {
        let commit = ring.commit();
        let total_frames = total(commit, planned_seconds);
        if total_frames != self.total_frames {
            raw.clear();
            self.total_frames = total_frames;
        }
        let slice = self.slice_frames();
        // About eleven seconds: the 256 latent frames a window renders again, plus margin.
        let redo = u64::from(SAMPLE_RATE_HZ) * 11 / slice + 1;
        let keep = raw.len().saturating_sub(redo as usize);
        raw.truncate(keep);
        let mut start = keep as u64 * slice;
        // A slice is written only once it is complete, except the last one at the end.
        while start < commit && raw.len() < BARS {
            let end = (start + slice).min(commit);
            if end - start < slice && end < total_frames {
                break;
            }
            let mut peak = 0.0f32;
            // Every fourth frame is enough for a bar, and keeps the 30 ms tick cheap.
            let mut index = start;
            while index < end {
                if let Some((left, right)) = ring.read_frame(index) {
                    peak = peak.max(left.abs()).max(right.abs());
                }
                index += 4;
            }
            raw.push(peak.min(1.0));
            start = end;
        }
        self.peaks = raw.clone();
        self.normalize();
    }

    fn normalize(&mut self) {
        let loudest = self.peaks.iter().copied().fold(0.0f32, f32::max);
        if loudest > 0.0 {
            let gain = (0.9 / loudest).min(4.0);
            for peak in &mut self.peaks {
                *peak = (*peak * gain).clamp(0.0, 1.0);
            }
        }
    }
}

fn total(frames: u64, planned_seconds: Option<u32>) -> u64 {
    let planned = planned_seconds
        .map(|seconds| u64::from(seconds) * u64::from(SAMPLE_RATE_HZ))
        .unwrap_or(0);
    planned.max(frames).max(1)
}

pub fn clock(frames: u64) -> String {
    let seconds = frames / u64::from(SAMPLE_RATE_HZ);
    format!("{}:{:02}", seconds / 60, seconds % 60)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_partial_song_has_bars_only_for_written_audio() {
        let frames = SAMPLE_RATE_HZ as usize * 10;
        let samples = vec![0.5f32; frames * 2];
        let wave = Wave::from_samples(&samples, Some(100));
        assert_eq!(wave.peaks.len(), BARS / 10);
        assert!(wave.peaks.iter().all(|peak| *peak > 0.8));
    }

    #[test]
    fn a_finished_song_fills_every_bar() {
        let frames = SAMPLE_RATE_HZ as usize * 4;
        let samples = vec![0.1f32; frames * 2];
        let wave = Wave::from_samples(&samples, None);
        assert_eq!(wave.peaks.len(), BARS);
    }

    #[test]
    fn the_clock_reads_minutes_and_seconds() {
        assert_eq!(clock(0), "0:00");
        assert_eq!(clock(u64::from(SAMPLE_RATE_HZ) * 200), "3:20");
    }
}
