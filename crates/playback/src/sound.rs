//! Sends the sound of a preview to the speakers.

use std::{
    num::NonZero,
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU64, Ordering},
        mpsc::{Receiver, Sender, TryRecvError, channel, sync_channel},
    },
    thread,
    time::Duration,
};

use rodio::{ChannelCount, DeviceSinkBuilder, MixerDeviceSink, SampleRate, Source};
use rushes_media::{Preview, SOUND_CHANNELS, SOUND_RATE, SoundReader};

/// About one second of sound read in advance.
const BLOCKS_AHEAD: usize = 48;
/// Both channels together: 48 000 times two.
const SAMPLES_PER_SECOND: u128 = 96_000;

/// Sound being played. It stops when this value is dropped.
pub(crate) struct Sound {
    playing: Arc<AtomicBool>,
    samples: Arc<AtomicU64>,
    /// Receives one message once the speakers are open, or closes if they cannot be.
    opened: Receiver<()>,
    settled: bool,
    /// Closing this channel ends the thread that holds the speakers.
    _stop: Sender<()>,
}

impl Sound {
    /// Starts opening the speakers, to play from frame `from`. `None` if the preview has no sound.
    ///
    /// The system may take long to open them, so this happens in another thread.
    pub(crate) fn open(preview: &Preview, from: u64) -> Option<Self> {
        if !preview.has_sound {
            return None;
        }
        let playing = Arc::new(AtomicBool::new(false));
        let samples = Arc::new(AtomicU64::new(0));
        let (ready, opened) = channel();
        let (stop, stopped) = channel::<()>();
        let (preview, started, given) =
            (preview.clone(), Arc::clone(&playing), Arc::clone(&samples));
        thread::spawn(move || {
            let Some(speakers) = open_speakers(&preview, from, started, given) else {
                return;
            };
            if ready.send(()).is_ok() {
                // Nothing is ever sent: this waits until `Sound` is dropped.
                let _ = stopped.recv();
            }
            drop(speakers);
        });
        Some(Self {
            playing,
            samples,
            opened,
            settled: false,
            _stop: stop,
        })
    }

    /// Whether the speakers are open, or known to be unavailable.
    pub(crate) fn is_settled(&mut self) -> bool {
        self.settled = self.settled || self.opened.try_recv() != Err(TryRecvError::Empty);
        self.settled
    }

    pub(crate) fn start(&self) {
        self.playing.store(true, Ordering::Relaxed);
    }

    /// Length of the sound sent to the speakers so far.
    pub(crate) fn heard(&self) -> Duration {
        let samples = self.samples.load(Ordering::Relaxed);
        let nanos = u128::from(samples)
            .checked_mul(1_000_000_000)
            .and_then(|scaled| scaled.checked_div(SAMPLES_PER_SECOND))
            .and_then(|nanos| u64::try_from(nanos).ok());
        Duration::from_nanos(nanos.unwrap_or(0))
    }
}

fn open_speakers(
    preview: &Preview,
    from: u64,
    playing: Arc<AtomicBool>,
    given: Arc<AtomicU64>,
) -> Option<MixerDeviceSink> {
    let mut reader = SoundReader::open(preview, from).ok()?;
    let mut speakers = DeviceSinkBuilder::open_default_sink().ok()?;
    speakers.log_on_drop(false);
    let (sender, blocks) = sync_channel(BLOCKS_AHEAD);
    // Ends when the sound does, or when `blocks` is dropped.
    thread::spawn(move || {
        while let Ok(Some(block)) = reader.next_samples() {
            if sender.send(block).is_err() {
                return;
            }
        }
    });
    speakers.mixer().add(Samples {
        blocks,
        block: Vec::new().into_iter(),
        half_silence: false,
        playing,
        given,
    });
    Some(speakers)
}

/// Samples for the speakers. This runs in the system's sound thread, so it never waits: it gives
/// silence until it is started, or when reading is late.
struct Samples {
    blocks: Receiver<Vec<f32>>,
    block: std::vec::IntoIter<f32>,
    /// Silence is given two samples at a time, or left and right would be swapped.
    half_silence: bool,
    playing: Arc<AtomicBool>,
    given: Arc<AtomicU64>,
}

impl Samples {
    fn silence(&mut self) -> f32 {
        self.half_silence = !self.half_silence;
        0.0
    }
}

impl Iterator for Samples {
    type Item = f32;

    fn next(&mut self) -> Option<f32> {
        if self.half_silence || !self.playing.load(Ordering::Relaxed) {
            return Some(self.silence());
        }
        loop {
            if let Some(sample) = self.block.next() {
                self.given.fetch_add(1, Ordering::Relaxed);
                return Some(sample);
            }
            match self.blocks.try_recv() {
                Ok(block) => self.block = block.into_iter(),
                Err(TryRecvError::Empty) => return Some(self.silence()),
                Err(TryRecvError::Disconnected) => return None,
            }
        }
    }
}

const CHANNELS: ChannelCount = match NonZero::new(SOUND_CHANNELS) {
    Some(channels) => channels,
    None => NonZero::<u16>::MIN,
};
const RATE: SampleRate = match NonZero::new(SOUND_RATE) {
    Some(rate) => rate,
    None => NonZero::<u32>::MIN,
};

impl Source for Samples {
    fn current_span_len(&self) -> Option<usize> {
        None
    }

    fn channels(&self) -> ChannelCount {
        CHANNELS
    }

    fn sample_rate(&self) -> SampleRate {
        RATE
    }

    fn total_duration(&self) -> Option<Duration> {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_rate_matches_the_reader() {
        assert_eq!(
            SAMPLES_PER_SECOND,
            u128::from(SOUND_RATE) * u128::from(SOUND_CHANNELS)
        );
    }

    #[test]
    fn silence_never_swaps_left_and_right() {
        let (sender, blocks) = sync_channel(4);
        let playing = Arc::new(AtomicBool::new(false));
        let samples = Arc::new(AtomicU64::new(0));
        let mut source = Samples {
            blocks,
            block: Vec::new().into_iter(),
            half_silence: false,
            playing: Arc::clone(&playing),
            given: Arc::clone(&samples),
        };

        let mut given = vec![source.next()];
        // Started in the middle of a pair of silent samples.
        playing.store(true, Ordering::Relaxed);
        sender.send(vec![0.1, 0.2]).unwrap();
        given.extend((0..6).map(|_| source.next()));
        drop(sender);
        given.push(source.next());

        let expected = [0.0, 0.0, 0.1, 0.2, 0.0, 0.0, 0.0].map(Some);
        assert_eq!(given[..7], expected);
        // The second half of the last silence, then the end.
        assert_eq!((given[7], source.next()), (Some(0.0), None));
        assert_eq!(samples.load(Ordering::Relaxed), 2);
    }
}
