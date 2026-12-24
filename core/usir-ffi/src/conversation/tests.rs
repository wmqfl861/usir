// SPDX-License-Identifier: AGPL-3.0-only

//! What the tests of both kinds of conversations share.

use tokio::sync::watch;

use super::Backend;
use super::window::Window;
use crate::api::conversation::{MessageView, TimelineDiff, TimelineItem, WindowEdges, WindowStart};
use crate::session::tests::Screen;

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
