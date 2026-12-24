// SPDX-License-Identifier: AGPL-3.0-only

//! What a sync brought can come a second time: when the app was closed, or a
//! part of it failed, before all of it was dealt with. The app shows the same
//! then as if it had come once.

use usir_types::ReportReason;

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
}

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
        [&ways(false)[..], &ways(true), &[by_the_device]].concat()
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
            self.handle(&items).await;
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

    fn shown(&self, c: &Community) -> Shown {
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
        }
        let phone = |member| Phone {
            member,
            last: Vec::new(),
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
        let shown = self.phones.iter().map(|phone| phone.shown(&self.c));
        self.told.push((step, shown.collect()));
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
    let eve = s.id(2);
    s.engine(1).leave(&space).await.unwrap();
    s.engine(0).ban(&space, &eve, Some("发广告")).await.unwrap();
    s.then("Bob leaves, Eve is banned").await;
    s.engine(1).join(s.c.elsewhere()).await.unwrap();
    s.engine(0).unban(&space, &eve).await.unwrap();
    s.then("Bob is back, Eve may be").await;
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
        assert_eq!(once.states(1)[5..], [Member, left, invited, Member]);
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
        assert_eq!(once.states(1)[..3], [Member, Left, Member]);
        let channels = &once.told[0].1[1].view.as_ref().unwrap().channels;
        assert!(
            channels
                .iter()
                .all(|c| matches!(c.access, ChannelAccess::Joined { .. }))
        );
        assert!(matches!(once.states(1)[3], Dissolved { at: Some(_) }));
        assert_eq!(once.states(2)[1], Banned { by_operator: false });
        assert_same(once, joins(way).await);
    }
}
