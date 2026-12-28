// SPDX-License-Identifier: AGPL-3.0-only

//! How many messages the user has not read in the channels of a community, and
//! whether they have muted it. The engine knows neither: the archive counts
//! the messages, as it does in every conversation, and it has what is muted.

use std::collections::HashMap;
use std::sync::Arc;

use futures::StreamExt;
use futures::stream::{BoxStream, select, unfold};
use usir_community::view::Hint;
use usir_community::{CommunityState, view};
use usir_core::online::QuietRooms;
use usir_store::SqlArchive;
use usir_types::archive::ArchiveChange;
use usir_types::{Archive, ConversationId, RoomId};

use super::named;
use crate::api::community::{ChannelAccess, CommunityView};
use crate::api::conversation::MuteState;

/// How many commits are looked at together when there are many.
const AT_ONCE: usize = 64;

enum News<T> {
    Views(T),
    Archive(Vec<Vec<ArchiveChange>>),
}

/// `views` with the numbers of unread messages in them, and with what the user
/// has muted: each as `archive` has it by then, and the last one again whenever
/// that is another way. `of` gives the communities in one of `views`.
pub(super) fn counted<T: Clone + Send + 'static>(
    views: BoxStream<'static, T>,
    archive: Option<Arc<SqlArchive>>,
    of: fn(&mut T) -> &mut [CommunityView],
) -> BoxStream<'static, T> {
    let Some(archive) = archive else {
        return views;
    };
    // From before the first look, which so misses nothing.
    let commits = archive.changes().ready_chunks(AT_ONCE);
    let news = select(views.map(News::Views), commits.map(News::Archive));
    let counts = Counts {
        archive,
        known: HashMap::new(),
        quiet: None,
    };
    unfold(
        (news, counts, None),
        move |(mut news, mut counts, mut last)| async move {
            loop {
                match news.next().await? {
                    News::Views(views) => last = Some(views),
                    News::Archive(commits) if counts.are_others_after(&commits) => {}
                    News::Archive(_) => continue,
                }
                if let Some(mut views) = last.clone() {
                    for view in of(&mut views) {
                        counts.put_into(view).await;
                    }
                    return Some((views, (news, counts, last)));
                }
            }
        },
    )
    .boxed()
}

/// What the user has muted in `community`. `None` when they are not a member,
/// and as long as the phone does not know its settings.
pub(crate) fn mute_of(community: &view::CommunityView, quiet: &QuietRooms) -> Option<MuteState> {
    let is_encrypted = community.hints.iter().find_map(|hint| match hint {
        Hint::Encryption { encrypted } => Some(*encrypted),
        _ => None,
    })?;
    let is_member = community.state == CommunityState::Member;
    is_member.then(|| mute_state(&community.community.space_id, is_encrypted, quiet))
}

/// The same in the community `space`, of which the user is a member.
fn mute_state(space: &RoomId, is_encrypted: bool, quiet: &QuietRooms) -> MuteState {
    MuteState {
        muted: quiet.of(space).is_some(),
        // The servers of an encrypted one cannot see whom a message mentions.
        mentions: (!is_encrypted).then(|| quiet.hears_of_mentions(space)),
    }
}

struct Counts {
    archive: Arc<SqlArchive>,
    /// Those of the channels that show; `None` when the archive is to be
    /// asked again.
    known: HashMap<ConversationId, Option<u32>>,
    /// What the user has muted. The same goes for that.
    quiet: Option<QuietRooms>,
}

impl Counts {
    /// Whether one of them can be another after `commits`.
    fn are_others_after(&mut self, commits: &[Vec<ArchiveChange>]) -> bool {
        let mut are_others = false;
        for change in commits.iter().flatten() {
            if QuietRooms::are_in(change) {
                self.quiet = None;
                are_others = true;
            }
            let (ArchiveChange::UnreadChanged { conversation, .. }
            | ArchiveChange::ConversationDeleted { id: conversation }) = change
            else {
                continue;
            };
            if let Some(count) = self.known.get_mut(conversation) {
                *count = None;
                are_others = true;
            }
        }
        are_others
    }

    async fn put_into(&mut self, view: &mut CommunityView) {
        for channel in &mut view.channels {
            channel.unread = match (&channel.room_id, channel.access) {
                (Some(room), ChannelAccess::Joined { .. }) => self.in_room(room).await,
                _ => 0,
            };
        }
        view.unread = view.channels.iter().map(|channel| channel.unread).sum();
        if self.quiet.is_none() {
            // After an error the next look may do.
            self.quiet = QuietRooms::read(&*self.archive).await.ok();
        }
        if let (Some(mute), Some(quiet), Ok(community)) = (&mut view.mute, &self.quiet, named(&view.community_id)) {
            *mute = mute_state(&community.space_id, mute.mentions.is_none(), quiet);
        }
    }

    async fn in_room(&mut self, room: &str) -> u32 {
        let channel = ConversationId::of_channel(&RoomId::new(room));
        if let Some(Some(count)) = self.known.get(&channel) {
            return *count;
        }
        // After an error the next look may do.
        let count = self.archive.unread(&channel).await.ok();
        self.known.insert(channel, count);
        count.unwrap_or_default()
    }
}
