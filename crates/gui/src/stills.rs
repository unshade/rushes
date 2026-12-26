//! Pictures of the source videos, read in the background so that the window never freezes.

use std::{
    collections::{BTreeMap, BTreeSet},
    sync::mpsc::{Receiver, Sender, channel},
    thread,
};

use eframe::egui::{ColorImage, Context, TextureHandle, TextureOptions};
use rushes_domain::{Grade, Media, MediaId};

use crate::light::Light;

/// A picture to read.
#[derive(Debug, Clone)]
pub struct StillRequest {
    /// Source video.
    pub media: Media,
    /// Colours.
    pub grade: Grade,
    /// Source frame.
    pub frame: u64,
    /// Width and height in pixels.
    pub size: (u32, u32),
}

/// Reads a picture as rows of red, green, blue bytes, or explains why it cannot.
pub type LoadStill = dyn Fn(&StillRequest) -> Result<Vec<u8>, String> + Send;

/// What identifies a picture: video, frame, size, colours.
pub(crate) type Key = (MediaId, u64, (u32, u32), Grade);

type Loaded = (Key, Result<(ColorImage, Light), String>);

/// A picture ready to be drawn, and the light it gives.
pub(crate) struct Still {
    pub(crate) texture: TextureHandle,
    pub(crate) light: Light,
}

/// Pictures already read, and the ones on their way.
pub(crate) struct Stills {
    context: Context,
    requests: Sender<(Key, StillRequest)>,
    results: Receiver<Loaded>,
    pending: BTreeSet<Key>,
    ready: BTreeMap<Key, Result<Still, String>>,
}

impl Stills {
    pub(crate) fn new(context: &Context, load: Box<LoadStill>) -> Self {
        let (requests, incoming) = channel::<(Key, StillRequest)>();
        let (outgoing, results) = channel();
        let repaint = context.clone();
        // The thread ends by itself when the window drops `requests`.
        thread::spawn(move || {
            let mut waiting = Vec::new();
            while let Some((key, request)) = next(&incoming, &mut waiting) {
                let image = load(&request)
                    .and_then(|pixels| image(request.size, &pixels))
                    .map(|image| {
                        let light = Light::of(&image);
                        (image, light)
                    });
                if outgoing.send((key, image)).is_err() {
                    return;
                }
                repaint.request_repaint();
            }
        });
        Self {
            context: context.clone(),
            requests,
            results,
            pending: BTreeSet::new(),
            ready: BTreeMap::new(),
        }
    }

    /// Takes in the pictures read since the last call.
    pub(crate) fn receive(&mut self) {
        while let Ok((key, image)) = self.results.try_recv() {
            self.pending.remove(&key);
            let still = image.map(|(image, light)| Still {
                texture: self
                    .context
                    .load_texture("still", image, TextureOptions::LINEAR),
                light,
            });
            self.ready.insert(key, still);
        }
    }

    /// Asks for a picture unless it is ready or already asked for.
    pub(crate) fn request(&mut self, key: Key, media: &Media) {
        if self.ready.contains_key(&key) || self.pending.contains(&key) {
            return;
        }
        let request = StillRequest {
            media: media.clone(),
            grade: key.3.clone(),
            frame: key.1,
            size: key.2,
        };
        if self.requests.send((key.clone(), request)).is_ok() {
            self.pending.insert(key);
        } else {
            self.ready
                .insert(key, Err("the picture reader has stopped".to_owned()));
        }
    }

    /// Whether a picture of this size is being read.
    pub(crate) fn is_reading(&self, size: (u32, u32)) -> bool {
        self.pending.iter().any(|key| key.2 == size)
    }

    pub(crate) fn get(&self, key: &Key) -> Option<&Result<Still, String>> {
        self.ready.get(key)
    }

    /// Frees the pictures that are not in `keep`.
    pub(crate) fn keep_only(&mut self, keep: &BTreeSet<Key>) {
        self.ready.retain(|key, _| keep.contains(key));
    }
}

/// Waits for work and returns the newest request: what the user is looking at now.
fn next<T>(incoming: &Receiver<T>, waiting: &mut Vec<T>) -> Option<T> {
    if waiting.is_empty() {
        waiting.push(incoming.recv().ok()?);
    }
    waiting.extend(incoming.try_iter());
    waiting.pop()
}

pub(crate) fn image((width, height): (u32, u32), pixels: &[u8]) -> Result<ColorImage, String> {
    let pixels_in = |length: u32| usize::try_from(length).map_err(|error| error.to_string());
    let size = [pixels_in(width)?, pixels_in(height)?];
    let expected = size[0]
        .checked_mul(size[1])
        .and_then(|count| count.checked_mul(3));
    // `from_rgb` panics on any other length.
    if expected != Some(pixels.len()) {
        return Err("the picture has the wrong size".to_owned());
    }
    Ok(ColorImage::from_rgb(size, pixels))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_newest_request_is_served_first() {
        let (sender, receiver) = channel();
        for number in 1..=3 {
            sender.send(number).unwrap();
        }
        drop(sender);
        let mut waiting = Vec::new();

        let served: Vec<_> = std::iter::from_fn(|| next(&receiver, &mut waiting)).collect();

        assert_eq!(served, [3, 2, 1]);
    }

    #[test]
    fn a_picture_with_missing_bytes_is_refused() {
        assert!(image((2, 2), &[0; 12]).is_ok());
        assert!(image((2, 2), &[0; 11]).is_err());
    }
}
