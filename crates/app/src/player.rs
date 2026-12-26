//! Connects the player to the window. Neither knows about the other.

use std::hash::{DefaultHasher, Hash, Hasher};

use anyhow::Context;
use directories::ProjectDirs;
use rushes_domain::{Project, TimelineId};
use rushes_gui::{PlayerPicture, PlayerStatus};
use rushes_playback::{Player, Status};

use crate::project_file::ProjectFile;

pub(crate) struct WindowPlayer(Player);

/// Creates a player that keeps its previews in the system's cache folder.
pub(crate) fn open(file: &ProjectFile) -> anyhow::Result<WindowPlayer> {
    let folders = ProjectDirs::from("", "", "rushes").context("the system has no cache folder")?;
    // One folder per project, because unused previews are deleted from it.
    let mut hasher = DefaultHasher::new();
    file.path().hash(&mut hasher);
    let cache = folders
        .cache_dir()
        .join("previews")
        .join(format!("{:016x}", hasher.finish()));
    Ok(WindowPlayer(Player::new(file.folder().to_owned(), cache)))
}

impl rushes_gui::Player for WindowPlayer {
    fn prepare(&mut self, project: &Project, timeline: &TimelineId) {
        self.0.prepare(project, timeline);
    }

    fn status(&mut self) -> PlayerStatus {
        match self.0.status() {
            Status::Preparing { done, total } => PlayerStatus::Preparing { done, total },
            Status::Ready => PlayerStatus::Ready,
            Status::Failed(reason) => PlayerStatus::Failed(reason),
        }
    }

    fn look_at(&mut self, frame: u64) {
        self.0.look_at(frame);
    }

    fn can_play(&mut self, from: u64) -> bool {
        self.0.can_play(from)
    }

    fn play(&mut self, from: u64) -> Result<(), String> {
        self.0.play(from)
    }

    fn pause(&mut self) {
        self.0.pause();
    }

    fn is_playing(&self) -> bool {
        self.0.is_playing()
    }

    fn next_picture(&mut self) -> Option<PlayerPicture> {
        let picture = self.0.next_picture()?;
        Some(PlayerPicture {
            frame: picture.frame,
            size: picture.size,
            pixels: picture.pixels,
        })
    }
}
