//! Makes previews in the background, always the one asked for last.

use std::{
    ops::ControlFlow,
    path::PathBuf,
    sync::mpsc::{Receiver, Sender, channel},
    thread,
};

use rushes_domain::{Project, TimelineId};
use rushes_media::{PreviewRequest, preview};

use crate::Status;

struct Order {
    number: u64,
    project: Project,
    timeline: TimelineId,
}

pub(crate) struct Preparation {
    orders: Sender<Order>,
    news: Receiver<(u64, Status)>,
    number: u64,
    status: Status,
}

impl Preparation {
    pub(crate) fn new(base: PathBuf, cache: PathBuf) -> Self {
        let (orders, incoming) = channel();
        let (outgoing, news) = channel();
        // Ends when `orders` is dropped.
        thread::spawn(move || work(&base, &cache, &incoming, &outgoing));
        Self {
            orders,
            news,
            number: 0,
            status: Status::Preparing { done: 0, total: 0 },
        }
    }

    pub(crate) fn start(&mut self, project: Project, timeline: TimelineId) {
        self.number = self.number.wrapping_add(1);
        let order = Order {
            number: self.number,
            project,
            timeline,
        };
        self.status = match self.orders.send(order) {
            Ok(()) => Status::Preparing { done: 0, total: 0 },
            Err(_) => Status::Failed("the preview maker has stopped".to_owned()),
        };
    }

    pub(crate) fn status(&mut self) -> &Status {
        while let Ok((number, status)) = self.news.try_recv() {
            // News about an abandoned preview may still arrive.
            if number == self.number {
                self.status = status;
            }
        }
        &self.status
    }
}

fn work(
    base: &std::path::Path,
    cache: &std::path::Path,
    orders: &Receiver<Order>,
    news: &Sender<(u64, Status)>,
) {
    let mut next = None;
    while let Some(order) = next.take().or_else(|| orders.recv().ok()) {
        let request = PreviewRequest {
            project: &order.project,
            base,
            timeline: &order.timeline,
            cache,
        };
        let result = preview(&request, |done, total| {
            next = orders.try_iter().last();
            let told = news.send((order.number, Status::Preparing { done, total }));
            if next.is_some() || told.is_err() {
                ControlFlow::Break(())
            } else {
                ControlFlow::Continue(())
            }
        });
        let status = match result {
            Ok(Some(preview)) => Status::Ready(preview),
            Ok(None) => continue,
            Err(error) => Status::Failed(error.to_string()),
        };
        if news.send((order.number, status)).is_err() {
            return;
        }
    }
}
