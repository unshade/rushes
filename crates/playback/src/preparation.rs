//! Makes the clips of a preview in the background, starting with the one the user is looking at.

use std::{
    collections::BTreeSet,
    path::PathBuf,
    sync::{
        Arc, Mutex, PoisonError,
        atomic::{AtomicU64, Ordering},
        mpsc::{Receiver, Sender, channel},
    },
    thread,
};

use rushes_domain::{Project, TimelineId};
use rushes_media::{Preview, PreviewRequest, delete_unused, prepare_clip};

use crate::Status;

/// Clips made at the same time. More gains nothing: they share the computer's video decoder.
const WORKERS: usize = 2;

struct Order {
    number: u64,
    project: Project,
    timeline: TimelineId,
}

enum News {
    Planned(Preview),
    ClipReady(usize),
    Failed(String),
}

/// What the window's thread tells the workers while they work.
#[derive(Default)]
struct Wishes {
    /// Number of the order that matters; older ones are abandoned.
    order: AtomicU64,
    /// Frame the user is looking at.
    frame: AtomicU64,
}

pub(crate) struct Preparation {
    orders: Sender<Order>,
    news: Receiver<(u64, News)>,
    wishes: Arc<Wishes>,
    number: u64,
    preview: Option<Preview>,
    ready: BTreeSet<usize>,
    error: Option<String>,
}

impl Preparation {
    pub(crate) fn new(base: PathBuf, cache: PathBuf) -> Self {
        let (orders, incoming) = channel::<Order>();
        let (outgoing, news) = channel();
        let wishes = Arc::new(Wishes::default());
        let shared = Arc::clone(&wishes);
        // Ends when `orders` is dropped.
        thread::spawn(move || {
            while let Ok(order) = incoming.recv() {
                let request = PreviewRequest {
                    project: &order.project,
                    base: &base,
                    timeline: &order.timeline,
                    cache: &cache,
                };
                let work = Work {
                    number: order.number,
                    request,
                    wishes: &shared,
                    news: &outgoing,
                };
                if let Err(error) = work.run() {
                    work.tell(News::Failed(error.to_string()));
                }
            }
        });
        Self {
            orders,
            news,
            wishes,
            number: 0,
            preview: None,
            ready: BTreeSet::new(),
            error: None,
        }
    }

    pub(crate) fn start(&mut self, project: Project, timeline: TimelineId) {
        self.number = self.number.wrapping_add(1);
        self.wishes.order.store(self.number, Ordering::Relaxed);
        self.preview = None;
        self.ready.clear();
        let order = Order {
            number: self.number,
            project,
            timeline,
        };
        self.error = self
            .orders
            .send(order)
            .err()
            .map(|_| "the preview maker has stopped".to_owned());
    }

    /// Tells which frame the user is looking at, so that it is made first.
    pub(crate) fn look_at(&self, frame: u64) {
        self.wishes.frame.store(frame, Ordering::Relaxed);
    }

    fn receive(&mut self) {
        while let Ok((number, news)) = self.news.try_recv() {
            // News about an abandoned preview may still arrive.
            if number != self.number {
                continue;
            }
            match news {
                News::Planned(preview) => self.preview = Some(preview),
                News::ClipReady(index) => {
                    self.ready.insert(index);
                }
                News::Failed(error) => self.error = Some(error),
            }
        }
    }

    pub(crate) fn status(&mut self) -> Status {
        self.receive();
        if let Some(error) = &self.error {
            return Status::Failed(error.clone());
        }
        let total = self
            .preview
            .as_ref()
            .map_or(0, |preview| preview.clips.len());
        let done = self.ready.len();
        if total > 0 && done == total {
            Status::Ready
        } else {
            Status::Preparing { done, total }
        }
    }

    /// The preview, if the clips on screen at `frame` are ready.
    pub(crate) fn playable_at(&mut self, frame: u64) -> Option<&Preview> {
        self.receive();
        let preview = self.preview.as_ref()?;
        let index = preview.clip_at(frame)?;
        let clip = preview.clips.get(index)?;
        let is_dissolving = frame.checked_sub(clip.start)? < clip.dissolve;
        let is_ready = self.ready.contains(&index)
            && (!is_dissolving || self.ready.contains(&index.checked_sub(1)?));
        is_ready.then_some(preview)
    }
}

/// One order being carried out.
struct Work<'a> {
    number: u64,
    request: PreviewRequest<'a>,
    wishes: &'a Wishes,
    news: &'a Sender<(u64, News)>,
}

impl Work<'_> {
    fn run(&self) -> Result<(), rushes_media::RenderError> {
        if self.is_abandoned() {
            return Ok(());
        }
        let preview = Preview::plan(&self.request)?;
        self.tell(News::Planned(preview.clone()));
        let mut missing = BTreeSet::new();
        for (index, clip) in preview.clips.iter().enumerate() {
            if clip.path.try_exists()? {
                self.tell(News::ClipReady(index));
            } else {
                missing.insert(index);
            }
        }
        let missing = Mutex::new(missing);
        thread::scope(|scope| {
            for worker in 0..WORKERS {
                let (preview, missing) = (&preview, &missing);
                scope.spawn(move || self.make_clips(preview, missing, worker));
            }
        });
        if !self.is_abandoned() {
            delete_unused(&self.request)?;
        }
        Ok(())
    }

    fn make_clips(&self, preview: &Preview, missing: &Mutex<BTreeSet<usize>>, worker: usize) {
        while !self.is_abandoned() {
            let looking_at = preview
                .clip_at(self.wishes.frame.load(Ordering::Relaxed))
                .unwrap_or(0);
            // The lock is released at the end of this statement, before the slow work.
            let next = take_nearest(
                &mut missing.lock().unwrap_or_else(PoisonError::into_inner),
                looking_at,
            );
            let Some(index) = next else {
                return;
            };
            match prepare_clip(&self.request, preview, index, worker) {
                Ok(()) => self.tell(News::ClipReady(index)),
                Err(error) => {
                    self.tell(News::Failed(error.to_string()));
                    return;
                }
            }
        }
    }

    fn is_abandoned(&self) -> bool {
        self.wishes.order.load(Ordering::Relaxed) != self.number
    }

    fn tell(&self, news: News) {
        // Fails only when the window is closing.
        let _ = self.news.send((self.number, news));
    }
}

/// Takes the first missing clip from `from` on, or else the first one before.
fn take_nearest(missing: &mut BTreeSet<usize>, from: usize) -> Option<usize> {
    let index = missing
        .range(from..)
        .next()
        .or_else(|| missing.first())
        .copied()?;
    missing.take(&index)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clips_are_made_from_the_playhead_on_then_from_the_start() {
        let mut missing = BTreeSet::from([0, 1, 3, 4]);

        let order: Vec<_> = std::iter::from_fn(|| take_nearest(&mut missing, 2)).collect();

        assert_eq!(order, [3, 4, 0, 1]);
    }
}
