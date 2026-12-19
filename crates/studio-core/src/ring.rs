//! A file of 48 kHz stereo float samples shared by two processes.
//!
//! The inference process writes frames, then publishes how many are audible.
//! The window maps the same file and reads that count. Playback never treats
//! unpublished frames as a song.
//!
//! Layout, little-endian: magic `MSAUDIO1`, sample rate, channel count,
//! capacity in frames, commit count at offset 24, song generation at offset
//! 32, then interleaved f32 frames.

use std::fs::OpenOptions;
use std::io::{self, ErrorKind};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use memmap2::MmapOptions;

use crate::request::SAMPLE_RATE_HZ;

const MAGIC: &[u8; 8] = b"MSAUDIO1";
const COMMIT_OFFSET: usize = 24;
const GENERATION_OFFSET: usize = 32;
const HEADER_LEN: usize = 40;
const CHANNELS: u32 = 2;

pub struct PcmRing {
    path: PathBuf,
    map: memmap2::MmapMut,
    capacity_frames: u64,
}

impl PcmRing {
    pub fn create(path: &Path, capacity_frames: u64) -> io::Result<Self> {
        let file = OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(true)
            .open(path)?;
        let len = HEADER_LEN as u64 + capacity_frames.saturating_mul(8);
        file.set_len(len)?;
        let mut map = unsafe { MmapOptions::new().len(len as usize).map_mut(&file)? };
        map[0..8].copy_from_slice(MAGIC);
        map[8..12].copy_from_slice(&SAMPLE_RATE_HZ.to_le_bytes());
        map[12..16].copy_from_slice(&CHANNELS.to_le_bytes());
        map[16..24].copy_from_slice(&capacity_frames.to_le_bytes());
        let ring = Self {
            path: path.to_path_buf(),
            map,
            capacity_frames,
        };
        ring.store(COMMIT_OFFSET, 0);
        ring.store(GENERATION_OFFSET, 0);
        Ok(ring)
    }

    pub fn open(path: &Path) -> io::Result<Self> {
        let file = OpenOptions::new().read(true).write(true).open(path)?;
        let len = file.metadata()?.len() as usize;
        if len < HEADER_LEN {
            return Err(io::Error::new(ErrorKind::InvalidData, "short ring"));
        }
        let map = unsafe { MmapOptions::new().map_mut(&file)? };
        if &map[0..8] != MAGIC {
            return Err(io::Error::new(ErrorKind::InvalidData, "not a ring"));
        }
        let sample_rate = u32::from_le_bytes(map[8..12].try_into().unwrap());
        let channels = u32::from_le_bytes(map[12..16].try_into().unwrap());
        let capacity_frames = u64::from_le_bytes(map[16..24].try_into().unwrap());
        if sample_rate != SAMPLE_RATE_HZ || channels != CHANNELS {
            return Err(io::Error::new(
                ErrorKind::InvalidData,
                "ring is not 48 kHz stereo",
            ));
        }
        Ok(Self {
            path: path.to_path_buf(),
            map,
            capacity_frames,
        })
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn commit(&self) -> u64 {
        self.load(COMMIT_OFFSET)
    }

    pub fn generation(&self) -> u64 {
        self.load(GENERATION_OFFSET)
    }

    /// Drop the published length and start a new song. Old frames stay on disk
    /// and stop being audible.
    pub fn begin_song(&self) {
        self.store(COMMIT_OFFSET, 0);
        let next = self.generation().wrapping_add(1);
        self.store(GENERATION_OFFSET, next);
    }

    /// Write interleaved stereo frames at `start` and publish the furthest end.
    pub fn write_frames(&self, start: u64, interleaved: &[f32]) -> io::Result<u64> {
        if interleaved.len() % 2 != 0 {
            return Err(io::Error::new(ErrorKind::InvalidInput, "stereo pairs"));
        }
        let frames = (interleaved.len() / 2) as u64;
        let end = start + frames;
        if end > self.capacity_frames {
            return Err(io::Error::new(ErrorKind::InvalidInput, "past the ring"));
        }
        unsafe {
            let base = self.map.as_ptr() as *mut u8;
            for (index, sample) in interleaved.iter().enumerate() {
                let at = HEADER_LEN + start as usize * 8 + index * 4;
                std::ptr::copy_nonoverlapping(sample.to_le_bytes().as_ptr(), base.add(at), 4);
            }
        }
        let published = self.commit().max(end);
        self.store(COMMIT_OFFSET, published);
        Ok(published)
    }

    /// Committed frames as interleaved stereo. Unpublished samples are left out.
    pub fn read_interleaved(&self) -> Vec<f32> {
        let frames = self.commit().min(self.capacity_frames);
        let mut samples = Vec::with_capacity(frames as usize * 2);
        for index in 0..frames {
            if let Some((left, right)) = self.read_frame(index) {
                samples.push(left);
                samples.push(right);
            }
        }
        samples
    }

    /// One committed frame. Unpublished indexes, including a fresh ring, are `None`.
    pub fn read_frame(&self, index: u64) -> Option<(f32, f32)> {
        if index >= self.commit() || index >= self.capacity_frames {
            return None;
        }
        let offset = HEADER_LEN + index as usize * 8;
        let bytes = &self.map[offset..offset + 8];
        let left = f32::from_le_bytes(bytes[0..4].try_into().ok()?);
        let right = f32::from_le_bytes(bytes[4..8].try_into().ok()?);
        Some((left, right))
    }

    fn load(&self, offset: usize) -> u64 {
        unsafe {
            let ptr = self.map.as_ptr().add(offset) as *const AtomicU64;
            (*ptr).load(Ordering::Acquire)
        }
    }

    fn store(&self, offset: usize, value: u64) {
        unsafe {
            let ptr = self.map.as_ptr().add(offset) as *const AtomicU64;
            (*ptr).store(value, Ordering::Release)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn temp_path(name: &str) -> PathBuf {
        let tick = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        std::env::temp_dir().join(format!("music-studio-{name}-{tick}.pcm"))
    }

    #[test]
    fn a_second_mapping_reads_committed_frames_and_ignores_the_rest() {
        let path = temp_path("ring");
        let writer = PcmRing::create(&path, 4).unwrap();
        let reader = PcmRing::open(&path).unwrap();
        assert_eq!(reader.commit(), 0);
        assert_eq!(reader.read_frame(0), None);

        writer.write_frames(0, &[0.25, -0.5, 0.125, 0.75]).unwrap();
        assert_eq!(reader.commit(), 2);
        assert_eq!(reader.read_frame(0), Some((0.25, -0.5)));
        assert_eq!(reader.read_frame(1), Some((0.125, 0.75)));
        assert_eq!(reader.read_frame(2), None);

        writer.begin_song();
        assert_eq!(reader.commit(), 0);
        assert_eq!(reader.read_frame(0), None);
        assert!(reader.generation() >= 1);
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn an_overlap_rewrite_does_not_shrink_the_commit() {
        let path = temp_path("overlap");
        let writer = PcmRing::create(&path, 8).unwrap();
        writer.write_frames(0, &[1.0, 1.0, 2.0, 2.0]).unwrap();
        writer.write_frames(0, &[3.0, 3.0]).unwrap();
        let reader = PcmRing::open(&path).unwrap();
        assert_eq!(reader.commit(), 2);
        assert_eq!(reader.read_frame(0), Some((3.0, 3.0)));
        assert_eq!(reader.read_frame(1), Some((2.0, 2.0)));
        let _ = std::fs::remove_file(&path);
    }
}
