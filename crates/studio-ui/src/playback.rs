//! The output device and what it is reading.
//!
//! The source is either the live ring, which the inference process is still
//! writing, or a finished song from the library. Frames past the ring's commit
//! are not a song: the device gets silence and the playhead waits there. If the
//! device cannot be opened, the window still runs.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{Device, FromSample, SampleFormat, SampleRate, SizedSample, Stream, StreamConfig};
use studio_core::{PcmRing, SAMPLE_RATE_HZ};

pub enum Source {
    Silent,
    Live(PcmRing),
    /// Interleaved 48 kHz stereo.
    Song(Arc<Vec<f32>>),
}

impl Source {
    /// Frames the device may read right now.
    fn available(&self) -> u64 {
        match self {
            Source::Silent => 0,
            Source::Live(ring) => ring.commit(),
            Source::Song(samples) => (samples.len() / 2) as u64,
        }
    }

    fn frame(&self, index: u64) -> Option<(f32, f32)> {
        match self {
            Source::Silent => None,
            Source::Live(ring) => ring.read_frame(index),
            Source::Song(samples) => {
                let at = index as usize * 2;
                Some((*samples.get(at)?, *samples.get(at + 1)?))
            }
        }
    }

    fn generation(&self) -> u64 {
        match self {
            Source::Live(ring) => ring.generation(),
            _ => 0,
        }
    }
}

/// Shared between the window and the audio callback. The callback never blocks:
/// if the window holds the source, that buffer is silence.
struct Shared {
    source: Mutex<Source>,
    playing: AtomicBool,
    /// Source frame under the playhead.
    position: AtomicU64,
    /// A seek the callback has not taken yet. `u64::MAX` means none.
    seek: AtomicU64,
}

const NO_SEEK: u64 = u64::MAX;

pub struct Player {
    shared: Arc<Shared>,
    stream: Option<Stream>,
    device_failed: bool,
}

impl Player {
    pub fn new() -> Self {
        Self {
            shared: Arc::new(Shared {
                source: Mutex::new(Source::Silent),
                playing: AtomicBool::new(false),
                position: AtomicU64::new(0),
                seek: AtomicU64::new(NO_SEEK),
            }),
            stream: None,
            device_failed: false,
        }
    }

    /// Swap what the device reads and put the playhead at the start.
    pub fn load(&mut self, source: Source, play: bool) {
        if let Ok(mut slot) = self.shared.source.lock() {
            *slot = source;
        }
        self.shared.position.store(0, Ordering::Release);
        self.shared.seek.store(0, Ordering::Release);
        self.shared.playing.store(play, Ordering::Release);
        if play {
            self.ensure_stream();
        }
    }

    pub fn is_playing(&self) -> bool {
        self.shared.playing.load(Ordering::Acquire)
    }

    pub fn set_playing(&mut self, play: bool) {
        if play {
            let available = self.available();
            if available > 0 && self.position() + 1 >= available && !self.is_live() {
                self.seek(0);
            }
            self.ensure_stream();
        }
        self.shared.playing.store(play, Ordering::Release);
    }

    pub fn toggle(&mut self) {
        let play = !self.is_playing();
        self.set_playing(play);
    }

    pub fn seek(&self, frame: u64) {
        self.shared.position.store(frame, Ordering::Release);
        self.shared.seek.store(frame, Ordering::Release);
    }

    pub fn position(&self) -> u64 {
        self.shared.position.load(Ordering::Acquire)
    }

    pub fn available(&self) -> u64 {
        self.shared
            .source
            .lock()
            .map(|source| source.available())
            .unwrap_or(0)
    }

    pub fn is_live(&self) -> bool {
        self.shared
            .source
            .lock()
            .map(|source| matches!(*source, Source::Live(_)))
            .unwrap_or(false)
    }

    fn ensure_stream(&mut self) {
        if self.stream.is_some() || self.device_failed {
            return;
        }
        self.stream = open_stream(Arc::clone(&self.shared));
        self.device_failed = self.stream.is_none();
    }
}

fn open_stream(shared: Arc<Shared>) -> Option<Stream> {
    let host = cpal::default_host();
    let device = host.default_output_device()?;
    let chosen = device.supported_output_configs().ok().and_then(|ranges| {
        ranges
            .filter(|range| {
                range.channels() >= 1
                    && range.min_sample_rate() <= SampleRate(SAMPLE_RATE_HZ)
                    && range.max_sample_rate() >= SampleRate(SAMPLE_RATE_HZ)
            })
            .min_by_key(|range| {
                (
                    range.channels().abs_diff(2),
                    range.sample_format() != SampleFormat::F32,
                )
            })
    });
    let open = |supported: cpal::SupportedStreamConfig| {
        let config = supported.config();
        let shared = Arc::clone(&shared);
        match supported.sample_format() {
            SampleFormat::I8 => build_stream::<i8>(&device, &config, shared),
            SampleFormat::I16 => build_stream::<i16>(&device, &config, shared),
            SampleFormat::I32 => build_stream::<i32>(&device, &config, shared),
            SampleFormat::I64 => build_stream::<i64>(&device, &config, shared),
            SampleFormat::U8 => build_stream::<u8>(&device, &config, shared),
            SampleFormat::U16 => build_stream::<u16>(&device, &config, shared),
            SampleFormat::U32 => build_stream::<u32>(&device, &config, shared),
            SampleFormat::U64 => build_stream::<u64>(&device, &config, shared),
            SampleFormat::F32 => build_stream::<f32>(&device, &config, shared),
            SampleFormat::F64 => build_stream::<f64>(&device, &config, shared),
            _ => None,
        }
    };

    chosen
        .and_then(|range| open(range.with_sample_rate(SampleRate(SAMPLE_RATE_HZ))))
        .or_else(|| open(device.default_output_config().ok()?))
}

fn build_stream<T: SizedSample + FromSample<f32>>(
    device: &Device,
    config: &StreamConfig,
    shared: Arc<Shared>,
) -> Option<Stream> {
    let channels = usize::from(config.channels);
    let rate = config.sample_rate.0;
    if channels == 0 || rate == 0 {
        return None;
    }
    let step = f64::from(SAMPLE_RATE_HZ) / f64::from(rate);
    let mut source_pos = 0.0_f64;
    let mut seen_generation = None;
    let stream = device
        .build_output_stream(
            config,
            move |data: &mut [T], _| {
                let Ok(source) = shared.source.try_lock() else {
                    data.fill(T::EQUILIBRIUM);
                    return;
                };
                let seek = shared.seek.swap(NO_SEEK, Ordering::AcqRel);
                if seek != NO_SEEK {
                    source_pos = seek as f64;
                }
                let generation = source.generation();
                if seen_generation != Some(generation) {
                    if seen_generation.is_some() && seek == NO_SEEK {
                        source_pos = 0.0;
                    }
                    seen_generation = Some(generation);
                }
                if !shared.playing.load(Ordering::Acquire) {
                    data.fill(T::EQUILIBRIUM);
                    return;
                }
                let available = source.available();
                let live = matches!(*source, Source::Live(_));
                for frame in data.chunks_mut(channels) {
                    let index = source_pos.floor() as u64;
                    let sample = if index < available {
                        source.frame(index)
                    } else {
                        None
                    };
                    let Some((left, right)) = sample else {
                        frame.fill(T::EQUILIBRIUM);
                        continue;
                    };
                    write_frame(frame, left, right);
                    source_pos += step;
                }
                let index = source_pos.floor() as u64;
                shared
                    .position
                    .store(index.min(available), Ordering::Release);
                // A finished song stops at its end. The live ring waits for more.
                if !live && available > 0 && index >= available {
                    shared.playing.store(false, Ordering::Release);
                }
            },
            |error| eprintln!("playback: {error}"),
            Some(Duration::from_millis(200)),
        )
        .ok()?;
    stream.play().ok()?;
    Some(stream)
}

fn write_frame<T: SizedSample + FromSample<f32>>(frame: &mut [T], left: f32, right: f32) {
    // Keep +1 below the signed integer conversion's exclusive upper bound.
    let convert = |sample: f32| {
        let sample = match T::FORMAT {
            SampleFormat::F32 | SampleFormat::F64 => sample,
            _ => sample.clamp(-1.0, 1.0 - f32::EPSILON / 2.0),
        };
        T::from_sample(sample)
    };
    match frame {
        [] => {}
        [only] => *only = convert(left * 0.5 + right * 0.5),
        [left_out, right_out, rest @ ..] => {
            *left_out = convert(left);
            *right_out = convert(right);
            rest.fill(T::EQUILIBRIUM);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn integer_outputs_keep_stereo_and_use_the_correct_silence() {
        let mut frame = [0_u16; 3];
        write_frame(&mut frame, -1.0, 1.0);
        assert_eq!(frame, [0, u16::MAX, 32_768]);
        let mut mono = [1_i16];
        write_frame(&mut mono, 0.75, -0.75);
        assert_eq!(mono, [0]);
    }
}
