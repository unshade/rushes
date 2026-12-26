//! One run of playback, from play to pause.

use std::{
    sync::mpsc::{Receiver, TryRecvError, sync_channel},
    thread,
    time::{Duration, Instant},
};

use rushes_domain::FrameRate;
use rushes_media::{PictureReader, Preview};

use crate::{clock::Clock, sound::Sound};

/// Pictures read in advance; each one takes about a megabyte.
const PICTURES_AHEAD: usize = 12;
/// Longest wait for the speakers. After that, the video plays without sound.
const SOUND_PATIENCE: Duration = Duration::from_secs(2);

/// A picture to show.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Picture {
    /// Timeline frame.
    pub frame: u64,
    /// Width and height in pixels.
    pub size: (u32, u32),
    /// Rows of red, green, blue bytes.
    pub pixels: Vec<u8>,
}

pub(crate) struct Playing {
    size: (u32, u32),
    rate: FrameRate,
    from: u64,
    pictures: Receiver<Vec<u8>>,
    /// The next picture, when it was received before its time.
    early: Option<Vec<u8>>,
    /// Timeline frame of the next picture.
    next: u64,
    sound: Option<Sound>,
    opened: Instant,
    clock: Option<Clock>,
    ended: bool,
}

impl Playing {
    pub(crate) fn start(preview: &Preview, from: u64) -> Result<Self, String> {
        let mut reader = PictureReader::open(preview, from).map_err(|error| error.to_string())?;
        let (sender, pictures) = sync_channel(PICTURES_AHEAD);
        // Ends when the video does, or when `pictures` is dropped.
        thread::spawn(move || {
            while let Ok(Some(picture)) = reader.next_picture() {
                if sender.send(picture).is_err() {
                    return;
                }
            }
        });
        Ok(Self {
            size: preview.size,
            rate: preview.rate,
            from,
            pictures,
            early: None,
            next: from,
            sound: Sound::open(preview, from),
            opened: Instant::now(),
            clock: None,
            ended: false,
        })
    }

    pub(crate) fn has_ended(&self) -> bool {
        self.ended
    }

    /// The latest picture due, skipping the late ones.
    pub(crate) fn next_picture(&mut self) -> Option<Picture> {
        let mut due = None;
        while !self.ended {
            let pixels = match self.early.take() {
                Some(pixels) => pixels,
                None => match self.pictures.try_recv() {
                    Ok(pixels) => pixels,
                    Err(TryRecvError::Empty) => break,
                    Err(TryRecvError::Disconnected) => {
                        self.ended = true;
                        break;
                    }
                },
            };
            if self.next > self.frame_due() {
                self.early = Some(pixels);
                break;
            }
            due = Some(Picture {
                frame: self.next,
                size: self.size,
                pixels,
            });
            self.next = self.next.saturating_add(1);
        }
        due
    }

    /// Timeline frame to show now. The clock and the sound start together, once both are ready.
    fn frame_due(&mut self) -> u64 {
        let now = Instant::now();
        if self.clock.is_none()
            && let Some(sound) = &mut self.sound
        {
            if sound.is_settled() {
                sound.start();
            } else if now.saturating_duration_since(self.opened) < SOUND_PATIENCE {
                return self.from;
            }
        }
        let clock = self.clock.get_or_insert_with(|| Clock::start(now));
        let heard = self.sound.as_ref().map_or(Duration::ZERO, Sound::heard);
        let elapsed = clock.elapsed(now, heard);
        let nanos = u64::try_from(elapsed.as_nanos()).unwrap_or(u64::MAX);
        let frames = self.rate.frame_at(nanos).unwrap_or(0);
        self.from.saturating_add(frames)
    }
}
