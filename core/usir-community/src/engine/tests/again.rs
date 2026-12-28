// SPDX-License-Identifier: AGPL-3.0-only

//! What a sync brought can come a second time: when the app was closed, or a
//! part of it failed, before all of it was dealt with. And a server that takes
//! an account for new in a room gives it the room's last events, for a while
//! after the account came there more than once: how it was in the room before,
//! and out of it, comes again then. The app shows the same as if all of it had
//! come once.

use usir_types::ReportReason;

use super::profile::{Names, everywhere};
use super::*;

/// When the engine gets the items of a sync for the second time.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Again {
    Never,
    RightAway,
    /// Before the next sync, after what the user has done since.
    Later,
    /// From the device itself, as they are by then: the app was closed before
    /// it told the device that they are stored.
    ByTheDevice,
    /// Whenever there is something new in a room that the account is in: the
    /// server gives the last events before that once more.
    WithTheNext,
}

/// How many of the last events of a room a sync gives.
const TIMELINE: usize = 10;

/// How the phones of a story run.
#[derive(Clone, Copy, Debug)]
struct Way {
    again: Again,
    /// Whether the app starts anew after every sync, before its items come
    /// again if they do.
    restarts: bool,
}

impl Way {
    /// Every way in which the items come again.
    fn all() -> Vec<Self> {
        let ways = |restarts| [Again::RightAway, Again::Later].map(|again| Self { again, restarts });
        // The device brings them again only after a start.
        let by_the_device = Self {
            again: Again::ByTheDevice,
            restarts: true,
        };
        let with_the_next = Self {
            again: Again::WithTheNext,
            restarts: false,
        };
        [&ways(false)[..], &ways(true), &[by_the_device, with_the_next]].concat()
    }

    /// The same phones, whose items come only once.
    fn once(self) -> Self {
        let again = Again::Never;
        Self { again, ..self }
    }
}

struct Phone {
    member: Member,
    last: Vec<SyncItem>,
    /// The timeline of each room, as far as the syncs brought it.
    timelines: BTreeMap<RoomId, Vec<RoomEvent>>,
}

/// All that a phone shows of the community. The handles are made up anew at
/// every start.
#[derive(Debug, PartialEq)]
struct Shown {
    view: Option<CommunityView>,
    members: Vec<MemberEntry>,
    applications: Vec<Application>,
    waiting: Vec<WaitingMember>,
    banned: Vec<BannedAccount>,
    sent: Vec<SentReport>,
    received: Vec<ReceivedReport>,
    /// How the others see the account in the space and the channels.
    names: Names,
}

/// A community with the phones of its owner and of others, and what each of
/// them showed after each step.
struct Story {
    c: Community,
    way: Way,
    phones: Vec<Phone>,
    told: Vec<(&'static str, Vec<Shown>)>,
}

impl Phone {
    async fn handle(&self, items: &[SyncItem]) {
        for item in items {
            self.member.engine.handle(item).await.unwrap();
        }
    }

    /// Hands `items` over, and ahead of what is new in each room that the
    /// account is in the events before that, which change nothing about where
    /// it is with the community.
    async fn handle_with_those_before(&mut self, c: &Community, items: &[SyncItem]) {
        let mut begun = BTreeSet::new();
        for item in items {
            if let SyncItem::State(first) | SyncItem::Timeline(first) = item
                && begun.insert(&first.room_id)
            {
                let new = items.iter().filter_map(|item| match item {
                    SyncItem::Timeline(event) if event.room_id == first.room_id => Some(event.clone()),
                    _ => None,
                });
                let timeline = self.timelines.entry(first.room_id.clone()).or_default();
                let before = timeline.len();
                timeline.extend(new);
                let me = Some(self.member.id.as_str());
                let own = |event: &&RoomEvent| event.event_type == "m.room.member" && event.state_key.as_deref() == me;
                let last = timeline.iter().rfind(own).map(|event| &event.content["membership"]);
                let is_in = last.is_some_and(|membership| membership == "join");
                let from = timeline.len().saturating_sub(TIMELINE).min(before);
                let old = timeline[from..before].to_vec();
                for event in old.into_iter().filter(|_| is_in) {
                    let state = || self.member.engine.view(&c.space).map(|view| view.state);
                    let (was, told) = (state(), format!("{event:?}"));
                    self.member.engine.handle(&SyncItem::Timeline(event)).await.unwrap();
                    assert_eq!(state(), was, "{} hears once more of {told}", self.member.id);
                }
            }
            self.member.engine.handle(item).await.unwrap();
        }
    }

    async fn starts_anew(&mut self, c: &Community) {
        self.member = self.member.restart(c).await;
        self.member.engine.begin().await.unwrap();
    }

    async fn comes_again(&mut self, c: &Community, way: Way) {
        if way.restarts {
            self.starts_anew(c).await;
        }
        if matches!(way.again, Again::RightAway | Again::Later) {
            self.handle(&self.last).await;
        }
    }

    /// Like [`Member::settle`], and does what is due.
    async fn settle(&mut self, c: &Community, way: Way) {
        if way.again == Again::Later {
            self.comes_again(c, way).await;
        }
        let mut is_again = false;
        for _ in 0..20 {
            let client = self.member.client.clone();
            let mut items = client.sync_once(Duration::ZERO).await.unwrap();
            sort_by_room(&mut items, &self.member.id);
            if way.again == Again::WithTheNext {
                self.handle_with_those_before(c, &items).await;
            } else {
                self.handle(&items).await;
            }
            // What is amiss in a room a device says anew after every start.
            let is_all = items.iter().all(|item| matches!(item, SyncItem::KeyRuleAlert(_)));
            if way.again == Again::ByTheDevice && !is_all && !is_again {
                self.starts_anew(c).await;
                is_again = true;
                continue;
            }
            is_again = false;
            client.taken(client.position()).await.unwrap();
            if is_all {
                with_time(&c.clock, self.member.engine.tick()).await.unwrap();
                return;
            }
            self.last = items;
            if way.again != Again::Later {
                self.comes_again(c, way).await;
            }
        }
        panic!("the sync never settled");
    }

    async fn shown(&self, c: &Community) -> Shown {
        let (engine, space) = (&self.member.engine, &c.space);
        let mut view = engine.view(space);
        if let Some(inviter) = view.as_mut().and_then(|view| view.invited_by.as_mut()) {
            inviter.handle.clear();
        }
        let mut members = engine.members(space).unwrap_or_default();
        for member in &mut members {
            member.handle.clear();
        }
        Shown {
            view,
            members,
            applications: engine.applications(space).unwrap_or_default(),
            waiting: engine.waiting(space).unwrap_or_default(),
            banned: engine.banned(space).unwrap_or_default(),
            sent: engine.sent_reports(space),
            received: engine.received_reports(space),
            names: c.names_of(&self.member.id).await,
        }
    }
}

impl Story {
    /// `mode`: `open` or `approval`. The owner's phone is the first one.
    async fn new(mode: &str, others: &[&str], way: Way) -> Self {
        let c = Community::new(mode).await;
        let mut members = vec![c.owner_app().await];
        for name in others {
            members.push(c.cross_signed_member(name).await);
            c.server.set_global_name(&user(name), Some(name)).unwrap();
        }
        let phone = |member| Phone {
            member,
            last: Vec::new(),
            timelines: BTreeMap::new(),
        };
        Self {
            c,
            way,
            phones: members.into_iter().map(phone).collect(),
            told: Vec::new(),
        }
    }

    fn engine(&self, who: usize) -> &Engine {
        &self.phones[who].member.engine
    }

    fn id(&self, who: usize) -> UserId {
        self.phones[who].member.id.clone()
    }

    /// Every phone hears of what the others did, and has the time for what it
    /// does by itself.
    async fn then(&mut self, step: &'static str) {
        for _ in 0..3 {
            for phone in &mut self.phones {
                phone.settle(&self.c, self.way).await;
            }
            self.c.clock.advance(Duration::from_secs(60));
            for phone in &self.phones {
                with_time(&self.c.clock, phone.member.engine.tick()).await.unwrap();
            }
        }
        let mut shown = Vec::new();
        for phone in &self.phones {
            shown.push(phone.shown(&self.c).await);
        }
        self.told.push((step, shown));
    }

    /// Where `who` was with the community after each step.
    fn states(&self, who: usize) -> Vec<CommunityState> {
        let state = |shown: &Vec<Shown>| shown[who].view.as_ref().map(|view| view.state);
        self.told.iter().filter_map(|(_, shown)| state(shown)).collect()
    }
}

/// Everything that a community which asks for approval has its members and
/// its owner go through.
async fn approvals(way: Way) -> Story {
    let mut s = Story::new("approval", &["carol", "dave", "eve"], way).await;
    let space = s.c.space.clone();
    let [carol, dave, eve] = [1, 2, 3].map(|who| s.id(who));
    for who in 1..4 {
        s.engine(who).apply(s.c.here(), Some("想一起读书")).await.unwrap();
    }
    s.then("three apply").await;
    for user in [&carol, &eve] {
        let sent = s.engine(0).approve(&space, user, &()).await.unwrap();
        assert_eq!(sent.stopped, None);
    }
    s.engine(0).reject(&space, &dave, Some("名额满了")).await.unwrap();
    s.c.closed(&dave, "refused", "$refused", Some("名额满了"));
    s.then("Carol and Eve are in, Dave is not").await;

    s.engine(1).set_nickname(&space, Some("小卡")).await.unwrap();
    let target = ReportTarget::Member(eve.clone());
    let report = s.engine(1).report(&space, &target, ReportReason::Spam, Some("发广告"));
    report.await.unwrap();
    s.then("Carol has another name, and reports Eve").await;
    let report = s.engine(0).received_reports(&space).pop().unwrap();
    s.engine(0).set_report_done(&space, &report.id, true).await.unwrap();
    s.engine(0).remove(&space, &eve, Some("发广告")).await.unwrap();
    s.then("the owner has dealt with it, and removes Eve").await;

    s.engine(2).apply(s.c.here(), None).await.unwrap();
    s.engine(3).apply(s.c.here(), None).await.unwrap();
    s.then("Dave and Eve apply again").await;
    s.engine(0).ban(&space, &eve, None).await.unwrap();
    s.c.closed(&eve, "banned", "$banned", None);
    let sent = s.engine(0).approve(&space, &dave, &()).await.unwrap();
    assert_eq!(sent.stopped, None);
    s.then("Eve is banned, Dave is in").await;

    s.engine(1).leave(&space).await.unwrap();
    s.then("Carol leaves").await;
    let sent = s.engine(0).invite(&space, &carol, &()).await.unwrap();
    assert_eq!(sent.stopped, None);
    s.then("the owner invites Carol").await;
    s.engine(1).join(s.c.here()).await.unwrap();
    s.then("Carol is back").await;
    s.engine(1).set_nickname(&space, None).await.unwrap();
    s.then("Carol goes by her own name again").await;
    s
}

/// The same for an open one, with members on another server: nobody puts
/// them into the channels.
async fn joins(way: Way) -> Story {
    let mut s = Story::new("open", &["bob", "eve"], way).await;
    let space = s.c.space.clone();
    for who in [1, 2] {
        s.engine(who).join(s.c.elsewhere()).await.unwrap();
    }
    s.then("two join").await;
    s.engine(1).set_nickname(&space, Some("小鲍")).await.unwrap();
    s.then("Bob has another name").await;
    let eve = s.id(2);
    s.engine(1).leave(&space).await.unwrap();
    s.engine(0).ban(&space, &eve, Some("发广告")).await.unwrap();
    s.then("Bob leaves, Eve is banned").await;
    s.engine(1).join(s.c.elsewhere()).await.unwrap();
    s.engine(0).unban(&space, &eve).await.unwrap();
    s.then("Bob is back, Eve may be").await;
    s.engine(1).set_nickname(&space, None).await.unwrap();
    s.then("Bob goes by his own name again").await;
    let dissolved = json!({ "v": 1, "dissolved_ts": s.c.clock.now().as_millis() });
    let dissolved = StateEvent::new(events::DISSOLVED, dissolved);
    s.c.service.send_state(&space, dissolved).await.unwrap();
    s.then("it is dissolved").await;
    s
}

fn assert_same(mut once: Story, mut again: Story) {
    // Only the phone that sent an application knows when. It forgets that if
    // it hears once more afterwards of what the application before came to.
    if again.way.again == Again::Later {
        for shown in [&mut once, &mut again].into_iter().flat_map(|story| &mut story.told) {
            let views = shown.1.iter_mut().filter_map(|shown| shown.view.as_mut());
            for view in views.filter(|view| view.state == CommunityState::Applied) {
                view.since = None;
            }
        }
    }
    assert_eq!(once.told.len(), again.told.len());
    for ((step, once), (_, shown)) in once.told.iter().zip(&again.told) {
        for (who, (once, shown)) in once.iter().zip(shown).enumerate() {
            assert_eq!(shown, once, "{:?}: {step}, phone {who}", again.way);
        }
    }
}

#[tokio::test]
async fn a_sync_that_comes_twice_changes_nothing_in_a_community_that_approves() {
    use CommunityState::*;
    let by_operator = false;
    for way in Way::all() {
        let once = approvals(way.once()).await;
        let (left, invited) = (Left, Invited);
        assert_eq!(once.states(1)[5..], [Member, left, invited, Member, Member]);
        let names = |step: usize| once.told[step].1[1].names.clone();
        assert_eq!([names(8), names(9)], ["小卡", "carol"].map(everywhere));
        assert_eq!(once.states(2)[..2], [Applied, Rejected]);
        let ends = [
            Applied,
            Member,
            Member,
            Removed { by_operator },
            Applied,
            Banned { by_operator },
        ];
        assert_eq!(once.states(3)[..6], ends);
        assert_same(once, approvals(way).await);
    }
}

#[tokio::test]
async fn a_sync_that_comes_twice_changes_nothing_in_an_open_community() {
    use CommunityState::*;
    for way in Way::all() {
        let once = joins(way.once()).await;
        assert_eq!(once.states(1)[..5], [Member, Member, Left, Member, Member]);
        let names = |step: usize| once.told[step].1[1].names.clone();
        assert_eq!([names(3), names(4)], ["小鲍", "bob"].map(everywhere));
        let channels = &once.told[0].1[1].view.as_ref().unwrap().channels;
        assert!(
            channels
                .iter()
                .all(|c| matches!(c.access, ChannelAccess::Joined { .. }))
        );
        assert!(matches!(once.states(1)[5], Dissolved { at: Some(_) }));
        assert_eq!(once.states(2)[2], Banned { by_operator: false });
        assert_same(once, joins(way).await);
    }
}

/// How `user` came into `room` and went, all of it, as the owner heard of it.
async fn comings_and_goings(c: &Community, room: &RoomId, user: &UserId) -> Vec<SyncItem> {
    let mut items = Vec::new();
    loop {
        let news = c.owner.sync_once(Duration::ZERO).await.unwrap();
        if news.is_empty() {
            return items;
        }
        items.extend(news.into_iter().filter(|item| {
            matches!(item, SyncItem::Timeline(event) if event.room_id == *room
                && event.event_type == "m.room.member"
                && event.state_key.as_deref() == Some(user.as_str()))
        }));
    }
}

/// What the account did with `item`, an event of its own membership.
fn did(item: &SyncItem) -> &str {
    match item {
        SyncItem::Timeline(event) => event.content["membership"].as_str().unwrap(),
        _ => panic!("{item:?}"),
    }
}

/// The first sync after an approval has the application and the invitation in
/// the timeline of the space too, and one after a comeback how the member was
/// out of it before. By then the app shows them as a member already.
#[tokio::test]
async fn how_a_member_was_not_in_yet_does_not_show_once_they_are() {
    let c = Community::new("approval").await;
    let (dave, _, due) = waits_a_day(&c, "dave").await;
    c.clock.set(due.saturating_sub(CHAT_FALLBACK_AFTER));
    let owner = user("owner");
    let shown = dave.view(&c);
    assert_eq!(shown.state, CommunityState::Member);
    for (sender, membership) in [
        (&dave.id, "knock"),
        (&owner, "invite"),
        (&dave.id, "leave"),
        (&owner, "leave"),
        (&owner, "ban"),
    ] {
        c.clock.advance(Duration::from_secs(1));
        let old = membership_event(&c, &dave.id, sender, membership);
        assert_eq!(dave.engine.handle(&old).await.unwrap(), [], "{membership}");
        assert_eq!(dave.view(&c), shown, "{membership}");
        assert_eq!(dave.engine.next_deadline(), Some(due), "{membership}");
    }
}

/// A member is let in again a week after they left or were removed, and nobody
/// invites them to the channels. The app waits a day for that, from now on:
/// whatever comes once more of the first time, and also when it could not read
/// the space right after the join. The reconciler does not say when it was:
/// too many others are waiting.
#[tokio::test]
async fn the_wait_for_the_history_begins_with_the_last_join() {
    for (readable, removed) in [(true, true), (true, false), (false, true), (false, false)] {
        let c = Community::new("approval").await;
        c.write_status_of_too_many().await;
        let (dave, knobs) = c.flaky_member("dave").await;
        let comes_in = async || {
            dave.engine.apply(c.here(), None).await.unwrap();
            c.owner.invite(&c.space, &dave.id).await.unwrap();
            let approval = dave.client.sync_once(Duration::ZERO).await.unwrap();
            for item in &approval {
                dave.engine.handle(item).await.unwrap();
            }
        };
        comes_in().await;
        dave.settle().await;
        let mut old = comings_and_goings(&c, &c.space, &dave.id).await;
        c.clock.advance(Duration::from_secs(7 * 24 * 60 * 60));
        match removed {
            true => c.owner.kick(&c.space, &dave.id, None).await.unwrap(),
            false => {
                dave.engine.leave(&c.space).await.unwrap();
            }
        }
        dave.settle().await;
        c.clock.advance(Duration::from_secs(60));
        knobs.state_unreadable.store(!readable, Ordering::SeqCst);
        comes_in().await;
        knobs.state_unreadable.store(false, Ordering::SeqCst);
        old.extend(comings_and_goings(&c, &c.space, &dave.id).await);
        let all: Vec<&str> = old.iter().map(did).collect();
        assert_eq!(all, ["knock", "invite", "join", "leave", "knock", "invite", "join"]);

        let back = c.clock.now();
        c.clock.advance(Duration::from_secs(1));
        for _ in 0..2 {
            let (shown, next) = (dave.view(&c), dave.engine.next_deadline());
            assert_eq!(shown.state, CommunityState::Member);
            for item in &old {
                dave.engine.handle(item).await.unwrap();
                assert_eq!(dave.view(&c), shown, "{readable} {removed}: {item:?}");
                assert_eq!(dave.engine.next_deadline(), next, "{readable} {removed}: {item:?}");
            }
            dave.settle().await;
            // It may have to read the space first.
            c.clock.advance(RETRY_AFTER);
            dave.engine.tick().await.unwrap();
            let due = back.saturating_add(CHAT_FALLBACK_AFTER);
            assert_eq!(dave.engine.next_deadline(), Some(due), "{readable} {removed}");
        }
    }
}

/// Every event has the time of the server that sent it. Only what the account
/// did itself, and the server has told of, goes by the clock that its next
/// events go by.
#[test]
fn what_the_account_did_last_has_the_time_of_its_server() {
    let (dave, owner) = (user("dave"), user("owner"));
    for (by, is_heard, before, last) in [
        (&dave, true, None, Some(5)),
        (&dave, true, Some(3), Some(5)),
        (&dave, true, Some(7), Some(7)),
        (&dave, false, Some(3), Some(3)),
        (&owner, true, Some(3), Some(3)),
        (&owner, true, None, None),
    ] {
        let mut f = Followed::new(CommunityRef {
            server_name: SERVER.into(),
            space_id: RoomId::new("!space"),
        });
        assert_eq!(f.own_until(&dave), None);
        let entry = StateEntry {
            event_type: "m.room.member".into(),
            state_key: dave.as_str().into(),
            sender: by.clone(),
            event_id: None,
            ts: Some(Timestamp::from_millis(5)),
            content: json!({ "membership": "join" }),
            replaced: None,
        };
        f.space.apply(&entry);
        f.space.members.get_mut(&dave).unwrap().assumed = !is_heard;
        f.own_until = before.map(Timestamp::from_millis);
        let case = format!("{by} {is_heard} {before:?}");
        assert_eq!(f.own_until(&dave), last.map(Timestamp::from_millis), "{case}");
    }
}

/// The clock of the account's server was ahead when they left, and is right
/// again. That they came back with another phone counts all the same.
#[tokio::test]
async fn a_comeback_counts_also_when_the_clock_of_the_server_went_back() {
    let c = Community::new("open").await;
    let [bob, other] = [c.joined("bob").await, c.member("bob").await];
    let now = c.clock.now();
    c.clock.advance(Duration::from_secs(60 * 60));
    bob.engine.leave(&c.space).await.unwrap();
    bob.settle().await;
    c.clock.set(now.saturating_add(Duration::from_secs(60)));
    other.client.join_via(&c.space, &[]).await.unwrap();
    bob.settle().await;
    assert_eq!(bob.view(&c).state, CommunityState::Member);
}

/// The app counts a join that it made itself from then on, not from when the
/// next sync tells of it, or of the time before. It may have started anew
/// since the member left, and may not get to read the space after the join.
#[tokio::test]
async fn a_join_made_here_counts_once() {
    for (restarted, readable) in [(false, true), (true, true), (false, false), (true, false)] {
        let c = Community::new("open").await;
        let (mut bob, knobs) = c.flaky_member("bob").await;
        bob.join_uninvited(&c).await;
        bob.settle().await;
        let mut old = comings_and_goings(&c, &c.space, &bob.id).await;
        c.clock.advance(Duration::from_secs(60 * 60));
        bob.engine.leave(&c.space).await.unwrap();
        bob.settle().await;
        if restarted {
            bob = bob.restart_flaky(&c, &knobs).await;
            bob.engine.begin().await.unwrap();
        }
        c.clock.advance(Duration::from_secs(60));
        knobs.state_unreadable.store(!readable, Ordering::SeqCst);
        bob.engine.join(c.elsewhere()).await.unwrap();
        old.extend(comings_and_goings(&c, &c.space, &bob.id).await);
        let all: Vec<&str> = old.iter().map(did).collect();
        assert_eq!(all, ["join", "leave", "join"]);

        let due = bob.engine.next_deadline();
        assert!(due.is_some_and(|due| due > c.clock.now()));
        c.clock.advance(Duration::from_secs(1));
        for item in &old {
            bob.engine.handle(item).await.unwrap();
            let next = bob.engine.next_deadline();
            assert_eq!(next, due, "restarted {restarted}, readable {readable}: {item:?}");
        }
    }
}

/// Another server gives the time of a removal, by a clock that may be behind
/// or ahead. It counts either way, and so do the comebacks after it, the last
/// of them one that this phone hears of together with the leave before it.
#[tokio::test]
async fn a_removal_counts_whatever_its_server_has_for_a_clock() {
    let c = Community::new("open").await;
    let [bob, other] = [c.member("bob").await, c.member("bob").await];
    bob.join_uninvited(&c).await;
    bob.settle().await;
    let day = Duration::from_secs(24 * 60 * 60);
    for is_ahead in [false, true] {
        c.clock.advance(Duration::from_secs(60 * 60));
        c.owner.kick(&c.space, &bob.id, None).await.unwrap();
        for mut item in bob.client.sync_once(Duration::ZERO).await.unwrap() {
            if let SyncItem::Timeline(event) = &mut item {
                event.origin_server_ts = match is_ahead {
                    true => event.origin_server_ts.saturating_add(day),
                    false => event.origin_server_ts.saturating_sub(day),
                };
            }
            bob.engine.handle(&item).await.unwrap();
        }
        let removed = CommunityState::Removed { by_operator: false };
        assert_eq!(bob.view(&c).state, removed, "{is_ahead}");
        c.clock.advance(Duration::from_secs(1));
        other.client.join_via(&c.space, &[]).await.unwrap();
        bob.settle().await;
        assert_eq!(bob.view(&c).state, CommunityState::Member, "{is_ahead}");
    }
    other.settle().await;
    c.clock.advance(Duration::from_secs(60 * 60));
    other.engine.leave(&c.space).await.unwrap();
    c.clock.advance(Duration::from_secs(1));
    other.client.join_via(&c.space, &[]).await.unwrap();
    bob.settle().await;
    assert_eq!(bob.access(&c, "general"), ChannelAccess::NotJoined);
    bob.stay_uninvited(&c).await;
    assert_eq!(bob.access(&c, "general"), full());
}

/// Somebody applied to the community once, so its channels are encrypted,
/// whatever its server says of it now.
#[tokio::test]
async fn an_application_shows_that_the_channels_are_encrypted_also_later() {
    let c = Community::new("open").await;
    let bob = c.joined("bob").await;
    assert_ne!(bob.rules(&c), c.encrypted_rules());
    let old = membership_event(&c, &bob.id, &bob.id, "knock");
    bob.engine.handle(&old).await.unwrap();
    assert_eq!(bob.view(&c).state, CommunityState::Member);
    assert_eq!(bob.rules(&c), c.encrypted_rules());
}

/// Another phone of the account left the community and came back, and was
/// closed before it did more. This one hears of both at once, and of how the
/// account got out of the channels before that or after.
#[tokio::test]
async fn a_comeback_on_another_phone_gets_the_member_into_the_channels() {
    for space_first in [true, false] {
        let c = Community::new("open").await;
        let bob = c.member("bob").await;
        bob.join_uninvited(&c).await;
        bob.settle().await;
        let other = c.member("bob").await;
        other.settle().await;
        c.clock.advance(Duration::from_secs(60 * 60));
        other.engine.leave(&c.space).await.unwrap();
        c.clock.advance(Duration::from_secs(1));
        other.client.join_via(&c.space, &[]).await.unwrap();
        c.clock.advance(Duration::from_secs(1));

        let mut items = bob.client.sync_once(Duration::ZERO).await.unwrap();
        items.sort_by_key(|item| {
            let of_the_space = matches!(item, SyncItem::Timeline(event) if event.room_id == c.space);
            of_the_space != space_first
        });
        for item in &items {
            bob.engine.handle(item).await.unwrap();
        }
        for (key, ..) in CHANNELS {
            assert_eq!(bob.access(&c, key), ChannelAccess::NotJoined, "{space_first}, {key}");
        }
        bob.stay_uninvited(&c).await;
        for (key, ..) in CHANNELS {
            assert_eq!(bob.access(&c, key), full(), "{space_first}, {key}");
        }
        assert_eq!(bob.engine.next_deadline(), None, "{space_first}");
    }
}

/// A member who came back and joined a chat channel without an invitation
/// does not see what was said before. That they were invited to it the first
/// time changes nothing; that an admin did so since, with another phone of
/// theirs, does.
#[tokio::test]
async fn how_a_member_came_to_be_in_a_channel_is_how_they_did_last() {
    let c = Community::new("approval").await;
    let dave = c.insider("dave").await;
    let general = c.room("general");
    let mut old = comings_and_goings(&c, general, &dave.id).await;
    c.clock.advance(Duration::from_secs(60));
    dave.engine.leave(&c.space).await.unwrap();
    dave.settle().await;
    dave.engine.apply(c.here(), None).await.unwrap();
    c.owner.invite(&c.space, &dave.id).await.unwrap();
    dave.settle().await;
    c.write_status(&[(&dave.id, c.clock.now(), &IN_ORDER)]).await;
    dave.settle().await;
    c.clock.advance(CHAT_FALLBACK_AFTER);
    dave.engine.tick().await.unwrap();
    let on_their_own = ChannelAccess::Joined {
        history: HistoryAccess::SinceJoined {
            joined_at: Some(c.clock.now()),
            reason: SinceJoinedReason::WithoutHistoryKeys,
        },
    };
    assert_eq!(dave.access(&c, "general"), on_their_own);

    old.extend(comings_and_goings(&c, general, &dave.id).await);
    let all: Vec<&str> = old.iter().map(did).collect();
    assert_eq!(all, ["invite", "join", "leave", "join"]);
    c.clock.advance(Duration::from_secs(1));
    for _ in 0..2 {
        for item in &old {
            dave.engine.handle(item).await.unwrap();
        }
        dave.settle().await;
        assert_eq!(dave.access(&c, "general"), on_their_own);
    }

    let other = c.member("dave").await;
    c.service.kick(general, &dave.id, None).await.unwrap();
    c.clock.advance(Duration::from_secs(1));
    c.owner.invite(general, &dave.id).await.unwrap();
    other.client.join_via(general, &[]).await.unwrap();
    dave.settle().await;
    assert_eq!(dave.access(&c, "general"), full());
}

/// The status of the community as a sync brings it.
async fn status(c: &Community) -> SyncItem {
    let mut state = c.service.room_state(&c.space).await.unwrap().into_iter();
    SyncItem::State(state.find(|event| event.event_type == events::STATUS).unwrap())
}

/// The app has seen a new channel, without the member in it yet, before it
/// gets to a sync from when there was none. The next one says that the member
/// is in that room, and only then that it is a channel.
#[tokio::test]
async fn a_channel_that_is_listed_again_has_the_member_in_it() {
    let mut c = Community::new("open").await;
    let bob = c.joined("bob").await;
    let before = status(&c).await;
    let news = c.create_channel("news").await;
    let channels = [&CHANNELS[..], &[("news", "新闻", "chat", 4)]].concat();
    let channels = StateEvent::new(events::CHANNELS, channel_list(&channels));
    c.service.send_state(&c.space, channels).await.unwrap();
    c.write_status(&[]).await;
    bob.settle().await;
    assert_eq!(bob.access(&c, "news"), ChannelAccess::NotJoined);

    bob.engine.handle(&before).await.unwrap();
    c.server.force_join(&news, &bob.id).unwrap();
    bob.settle().await;
    bob.engine.handle(&status(&c).await).await.unwrap();
    assert_eq!(bob.access(&c, "news"), full());
}
