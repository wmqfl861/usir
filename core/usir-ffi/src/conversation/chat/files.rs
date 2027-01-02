// SPDX-License-Identifier: AGPL-3.0-only

//! The files of a private chat. They go over the channel to the peer's phone
//! or through the server, and the engine finds out which. This puts together
//! what the two say about them.

use std::future::ready;
use std::sync::Arc;
use std::time::Duration;

use futures::future::FutureExt;
use futures::stream::{BoxStream, StreamExt, once, unfold};
use usir_core::online::{Modules, together};
use usir_dm::engine::{FileState, Progress as Sending, Transfer};
use usir_media::{Media, Progress};
use usir_types::{Clock, ConversationId, ErrorKind, MessageId, UsirError};

use crate::api::conversation::AttachmentState;

/// How often the app hears how far a file is, at most.
const EVERY: Duration = Duration::from_millis(100);

/// How the file of a message is that is not on this phone, as the engine has
/// it.
pub(super) fn is_now(state: FileState) -> AttachmentState {
    match state {
        FileState::Coming => AttachmentState::Transferring,
        FileState::Paused => AttachmentState::Paused,
        FileState::Failed(error) => AttachmentState::Failed { error },
        FileState::Gone => AttachmentState::Gone,
    }
}

/// How much of the file of a message has come or gone: now, and then every
/// tenth of a second at most. Ends when it is not on its way any more.
pub(in crate::conversation) fn progress(
    modules: Modules,
    clock: Arc<dyn Clock>,
    chat: &ConversationId,
    message: &MessageId,
) -> BoxStream<'static, Progress> {
    let Modules { chats, media, .. } = modules;
    let id = message.clone();
    let comes = chats
        .files(chat)
        .map(move |files| files.get(&id) == Some(&FileState::Coming));
    let id = message.clone();
    let leaves = chats.progress(chat).map(move |messages| {
        let mut messages = messages.into_iter();
        messages.any(|message| message.id == id && message.progress == Sending::Leaving)
    });
    // They end with the chat.
    let until_the_end = |is: BoxStream<'static, bool>| is.chain(once(ready(false))).boxed();
    let is_on_its_way = together(until_the_end(comes.boxed()), until_the_end(leaves.boxed()));
    let over_channel = chats.transfer(chat, message).map(|transfer| transfer.map(of_channel));
    let ways = together(over_channel.boxed(), through_server(&media, chat, message));
    now_and_then(how_far(is_on_its_way, ways), clock)
}

/// How far a file is that comes or leaves, as the two ways say: on the one
/// where it is further, when it goes both. It stays where it was while neither
/// says anything, and ends with being on its way.
fn how_far(
    comes_or_leaves: BoxStream<'static, (bool, bool)>,
    ways: BoxStream<'static, (Option<Progress>, Option<Progress>)>,
) -> BoxStream<'static, Progress> {
    let far = together(comes_or_leaves, ways).scan(None, |last, ((comes, leaves), (channel, server))| {
        *last = match (channel, server) {
            (Some(channel), Some(server)) => Some(further(channel, server)),
            _ => channel.or(server).or(*last),
        };
        let nothing_yet = Progress {
            leaves,
            ..Progress::default()
        };
        ready((comes || leaves).then_some(last.unwrap_or(nothing_yet)))
    });
    far.boxed()
}

/// The way that has more of a file. Each has its own total: the server gets
/// the file encrypted.
fn further(channel: Progress, server: Progress) -> Progress {
    let share = |way: Progress| Some((u128::from(way.done) << 64) / u128::from(way.total?.max(1)));
    if share(server) > share(channel) {
        server
    } else {
        channel
    }
}

fn of_channel(transfer: Transfer) -> Progress {
    let Transfer { done, total, leaves } = transfer;
    Progress {
        done,
        total: Some(total),
        leaves,
    }
}

/// The same for the way through the server; `None` while it is not on that.
fn through_server(media: &Media, chat: &ConversationId, message: &MessageId) -> BoxStream<'static, Option<Progress>> {
    let news = media.news(chat).map(drop);
    let (media, chat, message) = (media.clone(), chat.clone(), message.clone());
    let one_after_the_other = once(ready(())).chain(news).flat_map(move |()| {
        let progress = media.progress(&chat, &message);
        progress.map(Some).chain(once(ready(None)))
    });
    one_after_the_other.boxed()
}

/// The latest of `values` from time to time.
fn now_and_then<T: Send + 'static>(values: BoxStream<'static, T>, clock: Arc<dyn Clock>) -> BoxStream<'static, T> {
    let next = |(mut values, clock, is_first): (BoxStream<'static, T>, Arc<dyn Clock>, bool)| async move {
        if !is_first {
            clock.sleep(EVERY).await;
        }
        let mut now = values.next().await?;
        while let Some(later) = values.next().now_or_never() {
            now = later?;
        }
        Some((now, (values, clock, false)))
    };
    unfold((values, clock, true), next).boxed()
}

/// The bytes of the small version of a message's image. What is not here
/// comes from the server, if the message says that it is there, and otherwise
/// from the peer's phone, however long that cannot be reached.
pub(crate) async fn small(modules: &Modules, chat: &ConversationId, message: &MessageId) -> Result<Vec<u8>, UsirError> {
    let Modules { chats, media, .. } = modules;
    match media.small(chat, message).await {
        Err(error) if !error.is_retryable() && error.kind != ErrorKind::Cancelled => {}
        answer => return answer,
    }
    chats.small(chat, message).await?;
    // It is here now, or nobody gives it any more. Meanwhile the message can
    // have come through the server as well.
    match media.small(chat, message).await {
        Err(error) if error.kind == ErrorKind::Unsupported => {
            Err(UsirError::not_found("nobody has the image any more"))
        }
        answer => answer,
    }
}

/// Why the file of a message that somebody wanted has not come; `None` when
/// nobody says so.
pub(in crate::conversation) async fn error(
    modules: &Modules,
    chat: &ConversationId,
    message: &MessageId,
) -> Option<UsirError> {
    let files = modules.chats.files(chat).next().await?;
    match files.get(message) {
        Some(FileState::Failed(error)) => Some(error.clone()),
        Some(FileState::Paused) => Some(UsirError::network("only the phone of the peer has the file")),
        Some(FileState::Coming | FileState::Gone) | None => None,
    }
}

#[cfg(test)]
mod tests {
    use futures::channel::mpsc;
    use futures::future::pending;
    use usir_testkit::clock::ManualClock;

    use super::*;

    #[test]
    fn a_file_stays_where_it_was_when_its_way_ends() {
        let (now, comes_or_leaves) = mpsc::unbounded();
        let (says, ways) = mpsc::unbounded();
        let mut far = how_far(comes_or_leaves.boxed(), ways.boxed());
        let mut hears = move || far.next().now_or_never();
        let is_at = |done, total| Progress {
            done,
            total,
            leaves: true,
        };
        now.unbounded_send((false, true)).unwrap();
        for (way, far) in [
            (None, is_at(0, None)),
            (Some(is_at(1, Some(2))), is_at(1, Some(2))),
            (None, is_at(1, Some(2))),
        ] {
            says.unbounded_send((None, way)).unwrap();
            assert_eq!(hears(), Some(Some(far)));
        }
        now.unbounded_send((false, false)).unwrap();
        assert_eq!(hears(), Some(None));
    }

    #[test]
    fn a_file_on_both_ways_is_where_it_is_further() {
        let (says, ways) = mpsc::unbounded();
        let mut far = how_far(
            once(ready((false, true))).chain(pending().into_stream()).boxed(),
            ways.boxed(),
        );
        let is_at = |done, total| Progress {
            done,
            total,
            leaves: true,
        };
        let of_ten = |done| Some(is_at(done, Some(10)));
        for (channel, server, expected) in [
            (of_ten(3), None, of_ten(3)),
            (of_ten(3), Some(is_at(0, None)), of_ten(3)),
            (of_ten(3), Some(is_at(6, Some(20))), of_ten(3)),
            (of_ten(3), Some(is_at(7, Some(20))), Some(is_at(7, Some(20)))),
            // The server was slower, and nobody waits for it any more.
            (of_ten(4), None, of_ten(4)),
            (None, of_ten(1), of_ten(1)),
        ] {
            says.unbounded_send((channel, server)).unwrap();
            assert_eq!(far.next().now_or_never().flatten(), expected, "{channel:?} {server:?}");
        }
    }

    #[test]
    fn the_app_hears_from_time_to_time_how_far_a_file_is() {
        let clock = Arc::new(ManualClock::default());
        let (says, values) = mpsc::unbounded();
        let mut heard = now_and_then(values.boxed(), clock.clone());
        let mut hears = move || heard.next().now_or_never();
        let say = |values: [u32; 2]| values.map(|value| says.unbounded_send(value).unwrap());
        say([1, 2]);
        assert_eq!(hears(), Some(Some(2)));
        say([3, 4]);
        assert_eq!(hears(), None);
        clock.advance(EVERY);
        assert_eq!(hears(), Some(Some(4)));
    }
}
