// SPDX-License-Identifier: AGPL-3.0-only

//! What the tests of both kinds of conversations share.

use std::fs;
use std::path::{Path, PathBuf};

use tempfile::TempDir;
use tokio::sync::watch;

use super::Backend;
use super::window::Window;
use crate::api::conversation::{
    AttachmentInfo, AttachmentState, MessageContent, MessageView, NewContent, NewMessage, TimelineDiff, TimelineItem,
    WindowEdges, WindowStart,
};
use crate::session::tests::Screen;

/// An image of one pixel. As one that could move it has a small version.
pub(super) const DOT: &[u8] =
    b"GIF89a\x01\0\x01\0\x80\0\0\0\0\0\xff\xff\xff!\xf9\x04\x01\0\0\0\0,\0\0\0\0\x01\0\x01\0\0\x02\x02D\x01\0;";

/// A window that the app has open.
pub(super) struct Pane {
    pub(super) window: Window,
    pub(super) items: Screen<Vec<TimelineItem>>,
    pub(super) edges: Screen<WindowEdges>,
}

impl Pane {
    pub(super) async fn of(conversation: &(impl Backend + ?Sized), start: WindowStart) -> Self {
        let window = conversation.open_window(start).await.unwrap();
        let (shown, screen) = watch::channel(None);
        window.items(move |batch| {
            shown.send_modify(|items: &mut Option<Vec<TimelineItem>>| {
                let items = items.get_or_insert_default();
                for change in batch {
                    match change {
                        TimelineDiff::Reset { items: all } => *items = all,
                        TimelineDiff::Insert { index, item } => items.insert(index as usize, item),
                        TimelineDiff::Update { index, item } => items[index as usize] = item,
                        TimelineDiff::Remove { index } => drop(items.remove(index as usize)),
                    }
                }
            });
            true
        });
        let items = Screen::on(screen);
        let (shown, screen) = watch::channel(None);
        window.edges(move |edges| {
            shown.send_replace(Some(edges));
            true
        });
        Self {
            window,
            items,
            edges: Screen::on(screen),
        }
    }

    /// The message `id` once it is `so`.
    pub(super) async fn shows(&mut self, id: &str, so: impl Fn(&MessageView) -> bool) -> MessageView {
        let find = |items: &[TimelineItem]| {
            items.iter().find_map(|item| match item {
                TimelineItem::Message { message } if message.message_id == id => Some(message.clone()),
                _ => None,
            })
        };
        let items = self.items.shows(|items| find(items).is_some_and(|it| so(&it))).await;
        find(&items).unwrap()
    }
}

/// Where the app makes its copies of what the user sends.
pub(super) struct Copies(TempDir);

impl Copies {
    pub(super) fn new() -> Self {
        Self(tempfile::tempdir().unwrap())
    }

    pub(super) fn path(&self) -> PathBuf {
        self.0.path().join("copy")
    }

    pub(super) fn of(&self, file: &[u8]) -> String {
        fs::write(self.path(), file).unwrap();
        self.path().to_string_lossy().into_owned()
    }

    pub(super) fn are_gone(&self) -> bool {
        !self.path().exists()
    }

    /// The message with a copy of `file`.
    pub(super) fn file(&self, name: &str, file: &[u8]) -> NewMessage {
        plain(NewContent::File {
            path: self.of(file),
            name: name.to_owned(),
        })
    }
}

pub(super) fn plain(content: NewContent) -> NewMessage {
    let reply_to = None;
    NewMessage { content, reply_to }
}

pub(super) fn file_of(view: &MessageView) -> &AttachmentInfo {
    match &view.content {
        MessageContent::Image { file, .. } | MessageContent::Voice { file, .. } | MessageContent::File { file } => file,
        other => panic!("{other:?}"),
    }
}

pub(super) fn is_here(view: &MessageView) -> bool {
    file_of(view).state == AttachmentState::Local
}

/// How many files the archive has below `dir`, whoever they belong to.
pub(super) fn kept_in(dir: &Path) -> usize {
    let there = fs::read_dir(dir).unwrap().map(|entry| entry.unwrap().path());
    let counts = |path: PathBuf| match path.is_dir() {
        true => kept_in(&path),
        false => usize::from(dir.ends_with("files")),
    };
    there.map(counts).sum()
}

/// A PNG that has a size and nothing to see.
pub(super) fn png(width: u32, height: u32) -> Vec<u8> {
    let mut file = b"\x89PNG\r\n\x1a\n\0\0\0\x0dIHDR".to_vec();
    file.extend([width, height].map(u32::to_be_bytes).concat());
    file.extend(b"\x08\x06\0\0\0.CRC\0\0\0\0IEND.CRC");
    file
}
