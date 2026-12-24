// SPDX-License-Identifier: AGPL-3.0-only

//! What the app sees of the communities: how they are now, and again
//! whenever something of it changes, whoever logs in and out.

use std::collections::{BTreeMap, BTreeSet, btree_map};
use std::future::ready;
use std::sync::Arc;
use std::time::Duration;

use futures::stream::{BoxStream, once, unfold};
use futures::{FutureExt, StreamExt};
use usir_community::{ChannelKind, Engine, KeptCommunities, Update, view};
use usir_core::online::{Communities, Kept, Present, changes_only};
use usir_types::{Clock, CommunityRef, RoomId, Timestamp};

use super::unread::counted;
use crate::api::communities::CommunityListDiff;
use crate::api::community::{
    ApplicationListDiff, BannedAccount, BannedListDiff, CommunityState, CommunityView, GroupFileListDiff,
    JoinApplication, MemberEntry, MemberListDiff, WaitingListDiff, WaitingMember,
};
use crate::api::conversation::MessageView;
use crate::api::reports::{ReceivedReport, ReceivedReportListDiff};
use crate::conversation::Place;
use crate::core::Core;
use crate::lists::{ListChange, batches};

/// The changes of each of these lists as C1 has them.
macro_rules! list_diffs {
    ($($diff:ident: $item:ident),+ $(,)?) => {$(
        impl From<ListChange<$item>> for $diff {
            fn from(change: ListChange<$item>) -> Self {
                match change {
                    ListChange::Reset { items } => Self::Reset { items },
                    ListChange::Insert { index, item } => Self::Insert { index, item },
                    ListChange::Update { index, item } => Self::Update { index, item },
                    ListChange::Remove { index } => Self::Remove { index },
                }
            }
        }
    )+};
}

list_diffs! {
    CommunityListDiff: CommunityView,
    MemberListDiff: MemberEntry,
    ApplicationListDiff: JoinApplication,
    WaitingListDiff: WaitingMember,
    BannedListDiff: BannedAccount,
    GroupFileListDiff: MessageView,
    ReceivedReportListDiff: ReceivedReport,
}

/// How long until an archive is read again that could not be.
pub(super) const READ_AGAIN: Duration = Duration::from_secs(10);

/// The communities of whichever account is on this phone, those first that
/// it is a member of.
pub(crate) fn list(core: &Core) -> BoxStream<'static, Vec<CommunityListDiff>> {
    let clock = core.clock.clone();
    core.online.follow(move |present| {
        let archive = present.archive().cloned();
        let states = match present {
            Present::Nothing => once(ready(Vec::new())).boxed(),
            Present::Kept(kept) => from_archive(kept, &clock, |communities, now| {
                in_order(communities.communities(now).into_iter().map(Into::into))
            }),
            Present::AtWork(modules) => of_each(
                modules.communities,
                changed_one,
                |engine, space| engine.view(space).map(CommunityView::from),
                |views| in_order(views.cloned()),
            ),
        };
        let states = counted(states, archive, Vec::as_mut_slice);
        batches(states, |view| &view.community_id).boxed()
    })
}

/// What `read` finds of every community, as `shown` puts it together: now,
/// and again whenever one of them changes by `changed`, which gives the
/// community that an update is about. Only that one is read again.
pub(super) fn of_each<T: Send + 'static, S: Send + 'static>(
    communities: Communities,
    changed: fn(&Update) -> Option<&RoomId>,
    read: impl Fn(&Engine, &RoomId) -> Option<T> + Send + 'static,
    shown: impl Fn(btree_map::Values<'_, RoomId, T>) -> S + Send + 'static,
) -> BoxStream<'static, S> {
    let mut all: BTreeMap<RoomId, T> = BTreeMap::new();
    at_work(communities, move |engine, news| {
        let changed: BTreeSet<RoomId> = match news {
            None => {
                let views = engine.communities().into_iter();
                views.map(|view| view.community.space_id).collect()
            }
            Some(updates) => updates.iter().filter_map(changed).cloned().collect(),
        };
        for space in changed {
            match read(engine, &space) {
                Some(one) => drop(all.insert(space, one)),
                None => drop(all.remove(&space)),
            }
        }
        Some(shown(all.values()))
    })
}

/// Those first that the account is a member of, then the others, each by
/// name.
fn in_order(views: impl Iterator<Item = CommunityView>) -> Vec<CommunityView> {
    let mut views: Vec<CommunityView> = views.collect();
    views.sort_by(|one, other| {
        let place = |view: &CommunityView| view.state != CommunityState::Member;
        place(one)
            .cmp(&place(other))
            .then_with(|| one.name.cmp(&other.name))
            .then_with(|| one.community_id.cmp(&other.community_id))
    });
    views
}

/// One community: `opened` is how it was when the app opened it. Once it goes
/// off the list the account is out of it, and nothing more comes.
pub(crate) fn view(core: &Core, community: &CommunityRef, opened: CommunityView) -> BoxStream<'static, CommunityView> {
    // Nothing is left of it after the last one.
    let shown = Some((one(core, community), opened, true));
    unfold(shown, |shown| async {
        let (mut views, last, is_first) = shown?;
        loop {
            match views.next().await? {
                Some(now) if is_first || now != last => return Some((now.clone(), Some((views, now, false)))),
                Some(_) => {}
                None => return Some((out_of(last), None)),
            }
        }
    })
    .boxed()
}

/// How a community shows of which there is nothing any more.
fn out_of(view: CommunityView) -> CommunityView {
    CommunityView {
        link: None,
        state: CommunityState::Left,
        invited_by: None,
        since_ms: None,
        reason: None,
        dissolves_at_ms: None,
        mute: None,
        actions: Vec::new(),
        applications: 0,
        ..view
    }
}

/// One community as the list has it now, if it does.
pub(crate) async fn known(core: &Core, community: &CommunityRef) -> Option<CommunityView> {
    one(core, community).next().await.flatten()
}

/// One community of the list; `None` while it is not in it.
pub(super) fn one(core: &Core, community: &CommunityRef) -> BoxStream<'static, Option<CommunityView>> {
    let (space, clock) = (community.space_id.clone(), core.clock.clone());
    core.online.follow(move |present| {
        let engine = |engine: &Engine, space: &RoomId| engine.view(space).map(Into::into);
        let kept = |kept: &KeptCommunities, space: &RoomId, now| kept.view(space, now).map(Into::into);
        let archive = present.archive().cloned();
        let views = in_one(present, &space, &clock, changed_one, engine, kept);
        counted(views, archive, Option::as_mut_slice)
    })
}

/// Has the phone ask for as long as this goes on whether the server of the
/// community answers, which its view then says.
pub(crate) fn watch_server(core: &Core, community: &CommunityRef) -> impl Future<Output = ()> + Send + use<> {
    let space = community.space_id.clone();
    let watching = core.online.follow(move |present| {
        let space = space.clone();
        let watching = async move {
            if let Present::AtWork(modules) = present {
                modules.communities.watch_server(&space).await;
            }
        };
        watching.into_stream()
    });
    watching.collect()
}

/// The members of one community, as the user may see them.
pub(crate) fn members(core: &Core, community: &CommunityRef) -> BoxStream<'static, Vec<MemberListDiff>> {
    people(
        core,
        community,
        Engine::members,
        KeptCommunities::members,
        |one: &MemberEntry| &one.handle,
    )
}

/// The applications to one community that the user may review.
pub(crate) fn applications(core: &Core, community: &CommunityRef) -> BoxStream<'static, Vec<ApplicationListDiff>> {
    people(
        core,
        community,
        Engine::applications,
        nobody,
        |one: &JoinApplication| &one.user_id,
    )
}

/// Who waits for the invitations to its channels.
pub(crate) fn waiting(core: &Core, community: &CommunityRef) -> BoxStream<'static, Vec<WaitingListDiff>> {
    people(core, community, Engine::waiting, nobody, |one: &WaitingMember| {
        &one.user_id
    })
}

/// Who is banned from it.
pub(crate) fn banned(core: &Core, community: &CommunityRef) -> BoxStream<'static, Vec<BannedListDiff>> {
    people(core, community, Engine::banned, nobody, |one: &BannedAccount| {
        &one.user_id
    })
}

/// What only the owner and the admins see, who have to be logged in for it.
fn nobody<P>(_: &KeptCommunities, _: &RoomId, _: Timestamp) -> Option<Vec<P>> {
    None
}

/// A list of people in one community, which the engine gives, or what the
/// phone has kept: nobody for a community that is not in the list.
fn people<P, T, D>(
    core: &Core,
    community: &CommunityRef,
    of: fn(&Engine, &RoomId) -> Option<Vec<P>>,
    kept: fn(&KeptCommunities, &RoomId, Timestamp) -> Option<Vec<P>>,
    key: fn(&T) -> &str,
) -> BoxStream<'static, Vec<D>>
where
    P: 'static,
    T: From<P> + Clone + PartialEq + Send + 'static,
    D: From<ListChange<T>> + Send + 'static,
{
    let (space, clock) = (community.space_id.clone(), core.clock.clone());
    let shown = |people: Option<Vec<P>>| people.into_iter().flatten().map(T::from).collect::<Vec<T>>();
    core.online.follow(move |present| {
        let engine = move |engine: &Engine, space: &RoomId| shown(of(engine, space));
        let kept = move |communities: &KeptCommunities, space: &RoomId, now| shown(kept(communities, space, now));
        batches(in_one(present, &space, &clock, changed_one, engine, kept), key).boxed()
    })
}

/// What there is of one community, now and whenever it changes by `changed`,
/// which gives the community that an update is about: what `engine` finds of
/// it, or `kept` once nobody is logged in any more.
pub(super) fn in_one<T: Default + Send + 'static>(
    present: Present,
    space: &RoomId,
    clock: &Arc<dyn Clock>,
    changed: fn(&Update) -> Option<&RoomId>,
    engine: impl Fn(&Engine, &RoomId) -> T + Send + 'static,
    kept: impl FnOnce(&KeptCommunities, &RoomId, Timestamp) -> T + Send + 'static,
) -> BoxStream<'static, T> {
    let space = space.clone();
    match present {
        Present::Nothing => once(ready(T::default())).boxed(),
        Present::Kept(archive) => from_archive(archive, clock, move |communities, now| kept(communities, &space, now)),
        Present::AtWork(modules) => at_work(modules.communities, move |at_work, news| {
            let concerns = |updates: &[Update]| updates.iter().filter_map(changed).any(|changed| *changed == space);
            news.is_none_or(concerns).then(|| engine(at_work, &space))
        }),
    }
}

/// Where the channel of this kind is, of which a community has one: now, and
/// whenever that changes. `None` while the community has none, and while it is
/// not in the list. Whoever knows enough is to drop this and not just to leave
/// it: a change that shows waits for all who listen.
pub(super) fn places(
    present: Present,
    community: &CommunityRef,
    kind: ChannelKind,
    clock: &Arc<dyn Clock>,
) -> BoxStream<'static, Option<Place>> {
    let place = {
        let community = community.clone();
        move |view: Option<view::CommunityView>| {
            let mut channels = view?.channels.into_iter();
            let channel = channels.find(|channel| channel.kind == kind)?;
            Some(Place::new(community.clone(), channel.key, channel.room?))
        }
    };
    let engine = {
        let place = place.clone();
        move |engine: &Engine, space: &RoomId| place(engine.view(space))
    };
    let kept = move |kept: &KeptCommunities, space: &RoomId, now| place(kept.view(space, now));
    changes_only(in_one(present, &community.space_id, clock, changed_one, engine, kept))
}

/// The community that `update` says has changed.
fn changed_one(update: &Update) -> Option<&RoomId> {
    match update {
        Update::Changed(space) => Some(space),
        Update::Pinned(_) | Update::Reports(_) | Update::Alert { .. } | Update::ByOperator(_) => None,
    }
}

/// The community whose reports, or the people in them, `update` says have
/// changed.
pub(super) fn changed_reports(update: &Update) -> Option<&RoomId> {
    match update {
        Update::Changed(space) | Update::Reports(space) => Some(space),
        Update::Pinned(_) | Update::Alert { .. } | Update::ByOperator(_) => None,
    }
}

/// What `read` finds in the engine: first without any news, and then with all
/// that comes, unless it is `None`.
fn at_work<T: Send + 'static>(
    communities: Communities,
    read: impl FnMut(&Engine, Option<&[Update]>) -> Option<T> + Send + 'static,
) -> BoxStream<'static, T> {
    // From here on, so that nothing is missed.
    let updates = communities.updates();
    let states = unfold(
        (communities, updates, None, read),
        |(communities, mut updates, engine, mut read)| async {
            let (mut engine, mut news) = (engine, None);
            loop {
                match &engine {
                    Some(_) => news = Some(updates.next().await?),
                    None => engine = Some(communities.engine().await),
                }
                // It only reads: nothing is due after that.
                if let Some(item) = engine.as_ref().and_then(|engine| read(engine, news.as_deref())) {
                    return Some((item, (communities, updates, engine, read)));
                }
            }
        },
    );
    states.boxed()
}

/// What `read` finds in an archive that nobody is at work with, once.
fn from_archive<T: Send + 'static>(
    kept: Kept,
    clock: &Arc<dyn Clock>,
    read: impl FnOnce(&KeptCommunities, Timestamp) -> T + Send + 'static,
) -> BoxStream<'static, T> {
    let clock = clock.clone();
    once(async move {
        let communities = loop {
            match KeptCommunities::read(&*kept.archive, kept.user_id.clone()).await {
                Ok(communities) => break communities,
                Err(_) => clock.sleep(READ_AGAIN).await,
            }
        };
        read(&communities, clock.now())
    })
    .boxed()
}
