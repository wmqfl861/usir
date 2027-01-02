// SPDX-License-Identifier: AGPL-3.0-only

//! The engine under everything at once. A few people with the app are in two
//! communities, or out of them, and do what they like in any order, also two
//! things at a time, while their phones have no network, close the app in
//! the middle of something or hear of things late, their disks fail and the
//! community's server lags behind. Some lose their identity and make another
//! one, and those who knew the old one are asked whether it is still them.
//!
//! At any time a page of the app that reads again only what the engine says
//! has changed shows the same as the engine, and so does what the archive has
//! for a phone without a login. The keys of what was written before somebody
//! came in, a phone gives only to those whom its user has let in, under the
//! identity that they had then or that the user has confirmed since. And once
//! everything works again every phone shows what is so on the server, before
//! a restart and after it, and asks for nothing more, and the servers have
//! the files of the pictures that show and of no others.

use std::cell::{Cell, RefCell};
use std::pin::pin;

use proptest::prelude::*;
use usir_types::ReportReason;
use usir_types::media::InCommunity;

use self::phone::{Communities, Page, Phone, Trouble};
use self::reconciler::{Reconciler, There};
use super::*;
use crate::engine::manage::Change;
use crate::engine::origin::read_space;
use crate::engine::reports::{REPORT_SEEN_TO_FOR, Reports};
use crate::engine::reports::{ReceivedReport, ReportDelivery, ReportTarget, SentReport, SentReportState};
use crate::events::{FileUploaders, Report};

mod phone;
mod reconciler;

/// The account of the community's server that sets everything up.
const SERVICE: &str = "usir-service";

/// The owner of both communities, and three others. The last one is on
/// another server than the communities.
const PEOPLE: [&str; 4] = ["owner", "alice", "bob", "carol"];
const OWNER: usize = 0;
const CAROL: usize = 3;

/// How many others come and go in a crowd. One that comes and goes again is
/// more than one sync brings.
const CROWD: usize = 6;

/// An open community, and one that asks for approval.
const OPEN_ONE: usize = 0;
const CLOSED_ONE: usize = 1;

/// The servers, with all that is there.
pub(super) struct World {
    server: FakeMatrix,
    modules: FakeServer,
    script: Arc<Script>,
    identities: FakeIdentityNetwork,
    clock: Arc<ManualClock>,
    service: FakeMatrixClient,
    crowd: Vec<FakeMatrixClient>,
    communities: Communities,
}

impl World {
    async fn new() -> Self {
        let clock = Arc::new(ManualClock::new(ManualClock::DEFAULT_START));
        let server = FakeMatrix::with_clock(SERVER, clock.clone());
        let modules = FakeServer::new(&server);
        modules.add_community_elsewhere(&phone::dissolved_long_ago(), None);
        let mut crowd = Vec::new();
        for n in 0..CROWD {
            crowd.push(server.logged_in_client(&format!("guest{n}")).await);
        }
        Self {
            service: server.logged_in_client(SERVICE).await,
            crowd,
            server,
            modules,
            script: Arc::default(),
            identities: FakeIdentityNetwork::new(),
            clock,
            communities: Communities::default(),
        }
    }

    /// Lets the server of the communities do what there is to do. Tells
    /// whether there was anything.
    fn reconcile(&self) -> bool {
        let done = self.communities.each(|community| {
            community.tell_applicants();
            let mut rounds = 0;
            while community.pass() {
                rounds += 1;
                assert!(rounds < 10, "the reconciler comes to no end");
            }
            community.tell_applicants();
            rounds > 0
        });
        done.contains(&true)
    }

    /// Lets it do what it does by itself at a time.
    fn reconcile_what_is_due(&self) {
        let now = self.clock.now();
        let due = self.communities.each(|community| community.next_deadline());
        if due.into_iter().flatten().any(|at| at <= now) {
            self.reconcile();
        }
    }

    /// What the server does right away.
    fn answer_applicants(&self) {
        self.communities.each(Reconciler::tell_applicants);
    }
}

/// Runs `work` to its end, with the clock going on whenever all of it waits.
fn run<T>(clock: &ManualClock, work: impl Future<Output = T>) -> T {
    let mut work = pin!(work);
    let goes_on = Arc::new(GoesOn::default());
    let waker = Waker::from(goes_on.clone());
    for _ in 0..1_000_000 {
        if let Poll::Ready(out) = work.as_mut().poll(&mut Context::from_waker(&waker)) {
            return out;
        }
        if !goes_on.0.swap(false, Ordering::SeqCst) {
            clock.advance_to_next().expect("it waits, and not for a time");
        }
    }
    panic!("it comes to no end");
}

// -- what happens ---------------------------------------------------------------

/// Which of [`PEOPLE`], or [`WHOEVER_OWNS_IT`].
type Who = usize;

/// The owner of the community that it is about, as the phones have it.
const WHOEVER_OWNS_IT: Who = PEOPLE.len();

/// Whoever of them a phone is sending invitations to, or has yet to.
const WHOEVER_WAITS: Who = PEOPLE.len() + 1;

/// Which of the communities.
type Which = usize;

/// Which one on a list, counted round and round.
type Nth = usize;

/// What somebody changes in a community ([`Change`]).
#[derive(Clone, Debug)]
enum What {
    Name(u8),
    Description(Option<u8>),
    /// Another one, or none.
    Picture(bool),
    JoinMode(JoinMode),
    Retention(u32),
    HistoryVisible(bool),
    FileUploaders(FileUploaders),
    AddChannel(u8),
    RenameChannel(Nth, u8),
    MoveChannel(Nth, usize),
    RemoveChannel(Nth),
    MakeAdmin(Who),
    RevokeAdmin(Who),
    TransferTo(Who),
    /// For so many seconds.
    Mute(Who, u32),
    Unmute(Who),
    MuteAll(bool),
    List(u8),
    Unlist,
    JoinQuestion(Option<u8>),
    Dissolve,
}

/// What the operator of the communities' server does with a community.
#[derive(Clone, Debug)]
enum Does {
    Invite(Who),
    Remove(Who),
    Ban(Who),
    Unban(Who),
    /// They close it in so many seconds.
    Close(u32),
    /// They think better of it.
    Reopen,
}

/// What happens next.
#[derive(Clone, Debug)]
enum Op {
    /// They come in as the app offers it: join, accept an invitation, or
    /// apply.
    Enter(Who, Which),
    /// They leave, decline, or take their application back.
    Leave(Who, Which),
    /// They let one of the applicants in.
    Approve(Who, Which, Nth),
    /// They turn one of them down.
    Reject(Who, Which, Nth),
    Invite(Who, Which, Who),
    /// They send the invitations that one of the members waits for.
    Complete(Who, Which, Nth),
    Remove(Who, Which, Who),
    Ban(Who, Which, Who),
    Unban(Who, Which, Nth),
    /// They change something. The community's server and their app get to it
    /// meanwhile, or not.
    Change(Who, Which, What, bool),
    /// They go by another name there.
    Nickname(Who, Which, Option<u8>),
    /// They show another picture of their own there, or none.
    Picture(Who, Which, bool),
    /// They report one of the others to the owner and the admins.
    Report(Who, Which, Who),
    /// They take one of their reports off the list.
    Dismiss(Who, Which, Nth),
    /// They have dealt with a report that came in, or not after all.
    SeeTo(Who, Which, Nth),
    /// They delete a community that they are out of from their phone.
    Forget(Who, Which),
    /// They look at a community, and the app asks for its server.
    Look(Who, Which),
    Operator(Which, Does),
    /// Many others come, and stay or not.
    Crowd(Which, bool),
    /// Their app gets what is new.
    Fetch(Who),
    /// Their app gets to some of it.
    Handle(Who, u8),
    /// Their app does what is due.
    Tick(Who),
    /// The app starts again, and reads right away or later who the members
    /// are.
    Restart(Who, bool),
    Recall(Who),
    BackUp(Who),
    /// A new phone takes the place of theirs, with what the last backup has or
    /// without it, and with the encryption identity of the one before or, if
    /// that is lost, with another one.
    NewPhone(Who, bool, bool),
    /// They reset their encryption identity.
    NewIdentity(Who),
    /// They have a direct chat with one of the others.
    Chat(Who, Who),
    /// They look at the code on the phone of one of the others.
    Meet(Who, Who),
    /// Their app has asked who one of the others is, and they confirm it.
    Confirm(Who, Who),
    Network(Who, bool),
    /// One of their requests to come goes wrong.
    Trouble(Who, u8, Trouble),
    /// Their phone cannot store the next thing.
    FullDisk(Who),
    /// The system closes their app in the middle of what it does
    /// ([`phone::App::close_after`]). They open it again.
    Close(Who, u8, bool),
    /// The community's server gets to it.
    Reconcile,
    /// So many seconds go by.
    Wait(u32),
    /// Everybody gets to everything.
    Settle,
    /// Two of these at the same time.
    Both(Box<Op>, Box<Op>),
}

fn who() -> impl Strategy<Value = Who> {
    0..PEOPLE.len()
}

fn which() -> impl Strategy<Value = Which> {
    prop_oneof![1 => Just(OPEN_ONE), 2 => Just(CLOSED_ONE)]
}

fn nth() -> impl Strategy<Value = Nth> {
    0_usize..4
}

/// Whoever has a say, mostly.
fn admin() -> impl Strategy<Value = Who> {
    prop_oneof![3 => Just(WHOEVER_OWNS_IT), 1 => who()]
}

fn trouble() -> impl Strategy<Value = Trouble> {
    prop_oneof![
        2 => Just(Trouble::Lost),
        3 => Just(Trouble::Unanswered),
        1 => Just(Trouble::Limited),
        1 => Just(Trouble::Unavailable),
    ]
}

fn seconds() -> impl Strategy<Value = u32> {
    prop_oneof![
        4 => 1_u32..90,
        2 => 90_u32..7_200,
        1 => 7_200_u32..200_000,
        1 => 200_000_u32..1_000_000,
    ]
}

fn what() -> impl Strategy<Value = What> {
    let mode = prop_oneof![
        1 => Just(JoinMode::Open),
        2 => Just(JoinMode::Approval),
        2 => Just(JoinMode::Invite),
    ];
    let days = prop_oneof![Just(6_u32), Just(7), Just(30), Just(90), Just(365), Just(366)];
    let uploaders = prop_oneof![Just(FileUploaders::Members), Just(FileUploaders::Admins)];
    prop_oneof![
        2 => (0_u8..3).prop_map(What::Name),
        1 => prop::option::of(0_u8..3).prop_map(What::Description),
        3 => prop::bool::weighted(0.7).prop_map(What::Picture),
        3 => mode.prop_map(What::JoinMode),
        1 => days.prop_map(What::Retention),
        2 => any::<bool>().prop_map(What::HistoryVisible),
        1 => uploaders.prop_map(What::FileUploaders),
        3 => (0_u8..3).prop_map(What::AddChannel),
        1 => (nth(), 0_u8..3).prop_map(|(nth, name)| What::RenameChannel(nth, name)),
        1 => (nth(), 0_usize..5).prop_map(|(nth, to)| What::MoveChannel(nth, to)),
        2 => nth().prop_map(What::RemoveChannel),
        4 => who().prop_map(What::MakeAdmin),
        2 => who().prop_map(What::RevokeAdmin),
        3 => who().prop_map(What::TransferTo),
        2 => (who(), seconds()).prop_map(|(who, seconds)| What::Mute(who, seconds)),
        1 => who().prop_map(What::Unmute),
        2 => any::<bool>().prop_map(What::MuteAll),
        1 => (0_u8..3).prop_map(What::List),
        1 => Just(What::Unlist),
        1 => prop::option::of(0_u8..3).prop_map(What::JoinQuestion),
        1 => Just(What::Dissolve),
    ]
}

fn does() -> impl Strategy<Value = Does> {
    prop_oneof![
        3 => who().prop_map(Does::Invite),
        3 => who().prop_map(Does::Remove),
        2 => who().prop_map(Does::Ban),
        2 => who().prop_map(Does::Unban),
        1 => (3_600_u32..600_000).prop_map(Does::Close),
        1 => Just(Does::Reopen),
    ]
}

fn op() -> impl Strategy<Value = Op> {
    let both = (alone(), alone()).prop_map(|(one, other)| Op::Both(Box::new(one), Box::new(other)));
    prop_oneof![
        60 => alone(),
        10 => both,
        3 => (who(), any::<bool>()).prop_map(|(who, reads_all)| Op::Restart(who, reads_all)),
        2 => (who(), any::<bool>(), prop::bool::weighted(0.3))
            .prop_map(|(who, restores, is_lost)| Op::NewPhone(who, restores, is_lost)),
    ]
}

/// What can happen while something else does.
fn alone() -> impl Strategy<Value = Op> {
    prop_oneof![
        8 => (who(), which()).prop_map(|(who, c)| Op::Enter(who, c)),
        3 => (who(), which()).prop_map(|(who, c)| Op::Leave(who, c)),
        5 => (admin(), which(), nth()).prop_map(|(who, c, whom)| Op::Approve(who, c, whom)),
        1 => (admin(), which(), nth()).prop_map(|(who, c, whom)| Op::Reject(who, c, whom)),
        3 => (admin(), which(), who()).prop_map(|(who, c, whom)| Op::Invite(who, c, whom)),
        2 => (admin(), which(), nth()).prop_map(|(who, c, whom)| Op::Complete(who, c, whom)),
        2 => (admin(), which(), who()).prop_map(|(who, c, whom)| Op::Remove(who, c, whom)),
        2 => (admin(), which(), who()).prop_map(|(who, c, whom)| Op::Ban(who, c, whom)),
        2 => (admin(), which(), nth()).prop_map(|(who, c, whom)| Op::Unban(who, c, whom)),
        9 => (admin(), which(), what(), prop::bool::weighted(0.8))
            .prop_map(|(who, c, what, is_attended)| Op::Change(who, c, what, is_attended)),
        3 => (who(), which(), prop::option::of(0_u8..3)).prop_map(|(who, c, name)| Op::Nickname(who, c, name)),
        3 => (who(), which(), prop::bool::weighted(0.7)).prop_map(|(who, c, has)| Op::Picture(who, c, has)),
        5 => (who(), which(), who()).prop_map(|(who, c, whom)| Op::Report(who, c, whom)),
        1 => (who(), which(), nth()).prop_map(|(who, c, which)| Op::Dismiss(who, c, which)),
        1 => (admin(), which(), nth()).prop_map(|(who, c, which)| Op::SeeTo(who, c, which)),
        2 => (who(), which()).prop_map(|(who, c)| Op::Forget(who, c)),
        1 => (who(), which()).prop_map(|(who, c)| Op::Look(who, c)),
        4 => prop_oneof![who(), Just(WHOEVER_WAITS)].prop_map(Op::NewIdentity),
        1 => (who(), who()).prop_map(|(who, whom)| Op::Chat(who, whom)),
        1 => (who(), who()).prop_map(|(who, whom)| Op::Meet(who, whom)),
        3 => (admin(), who()).prop_map(|(who, whom)| Op::Confirm(who, whom)),
        2 => (which(), does()).prop_map(|(c, does)| Op::Operator(c, does)),
        1 => (which(), any::<bool>()).prop_map(|(c, stays)| Op::Crowd(c, stays)),
        4 => who().prop_map(Op::Fetch),
        4 => (who(), 1_u8..20).prop_map(|(who, n)| Op::Handle(who, n)),
        2 => who().prop_map(Op::Tick),
        1 => who().prop_map(Op::Recall),
        1 => who().prop_map(Op::BackUp),
        2 => (who(), any::<bool>()).prop_map(|(who, on)| Op::Network(who, on)),
        3 => (who(), 0_u8..6, trouble()).prop_map(|(who, after, how)| Op::Trouble(who, after, how)),
        1 => who().prop_map(Op::FullDisk),
        5 => (who(), 0_u8..10, any::<bool>()).prop_map(|(who, others, is_done)| Op::Close(who, others, is_done)),
        4 => Just(Op::Reconcile),
        3 => seconds().prop_map(Op::Wait),
        10 => Just(Op::Settle),
    ]
}

/// The world with everybody's phone.
struct Run {
    world: World,
    phones: Vec<Phone>,
    spaces: [RoomId; 2],
    /// Every report that somebody has sent, by its ID, and who.
    reports: RefCell<BTreeMap<String, (UserId, Report)>>,
}

impl Run {
    fn new() -> Self {
        let world = futures::executor::block_on(World::new());
        let clock = world.clock.clone();
        run(&clock, async {
            let mut phones = Vec::new();
            for name in PEOPLE {
                phones.push(Phone::new(&world, name, None, false, false).await);
            }
            world.server.make_remote_applicant(&user(PEOPLE[CAROL]));
            let mut spaces = Vec::new();
            for join_mode in [JoinMode::Open, JoinMode::Approval] {
                let new = NewCommunity {
                    name: "读书会".into(),
                    description: None,
                    avatar: None,
                    join_mode,
                    retention_days: Some(90),
                };
                let owner = &phones[OWNER];
                let (community, updates) = owner.engine.create(new).await.unwrap();
                owner.show(&updates);
                let elsewhere = [user(PEOPLE[CAROL])].into();
                let server = Reconciler::new(&world, community.space_id.clone(), elsewhere);
                world.communities.add(server);
                spaces.push(community.space_id);
            }
            let spaces = spaces.try_into().unwrap();
            let run = Self {
                world,
                phones,
                spaces,
                reports: RefCell::default(),
            };
            run.settle().await;
            run
        })
    }

    /// The community as the app of `who` has it.
    fn community(&self, who: Who, which: Which) -> CommunityRef {
        // One that asks for approval tells its applicants how that ended, by
        // an account that has to be on the community's server.
        let server = if who == CAROL && which == OPEN_ONE {
            ELSEWHERE
        } else {
            SERVER
        };
        CommunityRef {
            server_name: server.to_owned(),
            space_id: self.spaces[which].clone(),
        }
    }

    /// Whether the reports in a community reach `who`, and theirs somebody.
    /// Everybody has to know it by the same server for that.
    fn can_report(&self, who: &UserId, which: Which) -> bool {
        let who = PEOPLE.iter().position(|name| user(name) == *who).unwrap();
        self.community(who, which) == self.community(OWNER, which)
    }

    /// Everybody gets to everything that there is to do by now.
    async fn settle(&self) {
        for _ in 0..100 {
            let mut is_busy = self.world.reconcile();
            for phone in &self.phones {
                is_busy |= phone.catch_up().await;
                is_busy |= phone.tick().await;
            }
            if !is_busy {
                return;
            }
        }
        panic!("there is always something to do");
    }

    /// Time goes by, and whatever comes due meanwhile is done. A phone that
    /// has something to do gets what is new within the hour; the others are
    /// off, as far as anybody can tell.
    async fn wait(&self, until: Timestamp) {
        let clock = &self.world.clock;
        let mut caught_up = [clock.now(); PEOPLE.len()];
        for _ in 0..10_000 {
            let servers = self.world.communities.each(|community| community.next_deadline());
            let due = self
                .phones
                .iter()
                .filter_map(Phone::due_at)
                .chain(servers.into_iter().flatten());
            let Some(next) = due.min().filter(|at| *at <= until) else {
                clock.set(until.max(clock.now()));
                return;
            };
            clock.set(next.max(clock.now()));
            self.world.reconcile_what_is_due();
            for (phone, caught_up) in self.phones.iter().zip(&mut caught_up) {
                let hour = Duration::from_secs(60 * 60);
                let now = clock.now();
                if phone.due_at().is_some_and(|at| at <= now) && now >= caught_up.saturating_add(hour) {
                    phone.catch_up().await;
                    *caught_up = now;
                }
                phone.tick().await;
            }
        }
        panic!("something is due all the time");
    }

    fn step(&mut self, op: Op) {
        let clock = self.world.clock.clone();
        clock.advance(Duration::from_secs(1));
        run(&clock, async {
            match op {
                Op::Restart(who, reads_all) => self.restart(who, reads_all).await,
                Op::NewPhone(who, restores, is_lost) => {
                    let old = Some(&self.phones[who]);
                    self.phones[who] = Phone::new(&self.world, PEOPLE[who], old, restores, is_lost).await;
                    if is_lost {
                        self.phones[who].makes_an_identity(&self.world.server).await;
                    }
                    self.phones[who].start().await;
                }
                Op::Both(one, other) => drop(futures::join!(self.act(*one), self.act(*other))),
                op => self.act(op).await,
            }
            for who in 0..PEOPLE.len() {
                while self.phones[who].is_closed() {
                    self.restart(who, true).await;
                }
            }
        });
        self.world.answer_applicants();
    }

    async fn act(&self, op: Op) {
        match op {
            Op::Enter(who, which) => {
                let community = self.community(who, which);
                let view = self.phones[who].engine.view(&community.space_id);
                let state = view.map(|view| view.state);
                let joins = which == OPEN_ONE || state == Some(CommunityState::Invited);
                if state == Some(CommunityState::Applied) {
                    // The app does not offer it.
                    return;
                }
                if !joins {
                    // How an earlier application ended counts for this one
                    // for as long, because clocks differ.
                    self.wait(self.world.clock.now().saturating_add(CLOCK_SKEW)).await;
                }
                let phone = &self.phones[who];
                let done = match joins {
                    true => phone.does(phone.engine.join(community)).await,
                    false => phone.does(phone.engine.apply(community, Some("想一起读书"))).await,
                };
                phone.show(&done.unwrap_or_default());
            }
            Op::Leave(who, which) => {
                let phone = &self.phones[who];
                let done = phone.does(phone.engine.leave(&self.spaces[which])).await;
                phone.show(&done.unwrap_or_default());
            }
            Op::Approve(who, which, nth) => {
                let (phone, space) = (&self.phones[self.whoever(who, which)], &self.spaces[which]);
                let applications = phone.engine.applications(space).unwrap_or_default();
                if let Some(Application { user_id, .. }) = applications.iter().cycle().nth(nth) {
                    let approve = phone.engine.approve(space, user_id, &());
                    phone
                        .lets_in(space, user_id, self.identity(user_id).await, approve)
                        .await;
                }
            }
            Op::Reject(who, which, nth) => {
                let (phone, space) = (&self.phones[self.whoever(who, which)], &self.spaces[which]);
                let applications = phone.engine.applications(space).unwrap_or_default();
                if let Some(Application { user_id, .. }) = applications.iter().cycle().nth(nth) {
                    phone.does(phone.engine.reject(space, user_id, Some("人满了"))).await;
                }
            }
            Op::Invite(who, which, whom) => {
                let (phone, space) = (&self.phones[self.whoever(who, which)], &self.spaces[which]);
                let whom = user(PEOPLE[whom]);
                let invite = phone.engine.invite(space, &whom, &());
                phone.lets_in(space, &whom, self.identity(&whom).await, invite).await;
            }
            Op::Complete(who, which, nth) => {
                let (phone, space) = (&self.phones[self.whoever(who, which)], &self.spaces[which]);
                let waiting = phone.engine.waiting(space).unwrap_or_default();
                if let Some(WaitingMember { user_id, .. }) = waiting.iter().cycle().nth(nth) {
                    self.complete(phone, space, user_id).await;
                }
            }
            Op::Remove(who, which, whom) => {
                let (phone, space) = (&self.phones[self.whoever(who, which)], &self.spaces[which]);
                let whom = user(PEOPLE[whom]);
                phone.does(phone.engine.remove(space, &whom, Some("刷屏"))).await;
            }
            Op::Ban(who, which, whom) => {
                let (phone, space) = (&self.phones[self.whoever(who, which)], &self.spaces[which]);
                let whom = user(PEOPLE[whom]);
                phone.does(phone.engine.ban(space, &whom, Some("发广告"))).await;
            }
            Op::Unban(who, which, nth) => {
                let (phone, space) = (&self.phones[self.whoever(who, which)], &self.spaces[which]);
                let banned = phone.engine.banned(space).unwrap_or_default();
                if let Some(BannedAccount { user_id, .. }) = banned.iter().cycle().nth(nth) {
                    phone.does(phone.engine.unban(space, user_id)).await;
                }
            }
            Op::Change(who, which, what, is_attended) => {
                let who = self.whoever(who, which);
                let Some(change) = self.change(who, which, &what).await else {
                    return;
                };
                let phone = &self.phones[who];
                let is_done = Cell::new(false);
                let change = async {
                    phone.does(phone.engine.change(&self.spaces[which], change)).await;
                    is_done.set(true);
                };
                let meanwhile = async {
                    while is_attended && !is_done.get() {
                        self.world.reconcile();
                        phone.fetch().await;
                        while phone.waiting() > 0 {
                            phone.handle().await;
                        }
                        self.world.clock.sleep(Duration::from_secs(1)).await;
                    }
                };
                futures::join!(change, meanwhile);
            }
            Op::Nickname(who, which, name) => {
                let phone = &self.phones[who];
                let name = name.map(|name| format!("书友 {name}"));
                let change = phone.engine.set_nickname(&self.spaces[which], name.as_deref());
                phone.show(&phone.does(change).await.unwrap_or_default());
            }
            Op::Picture(who, which, has_one) => {
                let phone = &self.phones[who];
                let picture = match has_one {
                    true => {
                        phone
                            .uploads(&self.community(who, which), InCommunity::MemberPicture)
                            .await
                    }
                    false => None,
                };
                if has_one && picture.is_none() {
                    return;
                }
                let change = phone.engine.set_avatar(&self.spaces[which], picture.as_ref());
                phone.show(&phone.does(change).await.unwrap_or_default());
            }
            Op::Report(who, which, whom) => {
                let (phone, space) = (&self.phones[who], &self.spaces[which]);
                if !self.can_report(&phone.id, which) {
                    return;
                }
                let target = ReportTarget::Member(user(PEOPLE[whom]));
                phone
                    .does(phone.engine.report(space, &target, ReportReason::Spam, None))
                    .await;
                phone.show(&[Update::Reports(space.clone())]);
            }
            Op::Dismiss(who, which, nth) => {
                let (phone, space) = (&self.phones[who], &self.spaces[which]);
                let sent = phone.engine.sent_reports(space);
                if let Some(sent) = sent.iter().cycle().nth(nth) {
                    phone
                        .does(phone.engine.dismiss_report(space, &sent.report.report_id))
                        .await;
                    phone.show(&[Update::Reports(space.clone())]);
                }
            }
            Op::SeeTo(who, which, nth) => {
                let (phone, space) = (&self.phones[self.whoever(who, which)], &self.spaces[which]);
                let received = phone.engine.received_reports(space);
                if let Some(report) = received.iter().cycle().nth(nth) {
                    phone
                        .does(phone.engine.set_report_done(space, &report.id, !report.done))
                        .await;
                    phone.show(&[Update::Reports(space.clone())]);
                }
            }
            Op::Forget(who, which) => {
                let (phone, space) = (&self.phones[who], &self.spaces[which]);
                let forget = async {
                    let updates = phone.engine.forget_community(space).await?.with(Vec::new()).await?;
                    let records = phone.archive.records(ARCHIVE_MODULE, "").await?;
                    let left = records.iter().find(|(key, _)| key.contains(space.as_str()));
                    assert_eq!(left, None, "{} has forgotten {space}", phone.id);
                    Ok(updates)
                };
                let done = phone.does(forget).await;
                if done.is_some() || phone.is_closed() {
                    // If the app was closed, it is gone by now or not.
                    phone.known.borrow_mut().remove(space);
                }
                phone.show(&done.unwrap_or_default());
            }
            Op::Look(who, which) => {
                let phone = &self.phones[who];
                let done = phone.does(phone.engine.check_server(&self.spaces[which])).await;
                phone.show(&done.unwrap_or_default());
            }
            Op::NewIdentity(who) => {
                let Some(theirs) = self.phones.get(who).or_else(|| self.whoever_waits()) else {
                    return;
                };
                let identity = theirs.makes_an_identity(&self.world.server).await;
                for phone in &self.phones {
                    phone.may_take(&theirs.id, &identity);
                }
            }
            Op::Chat(who, whom) => {
                let whom = &self.phones[whom];
                self.phones[who].chats_with(&whom.id, whom.identity().await);
            }
            Op::Meet(who, whom) if who == whom => {}
            Op::Meet(who, whom) => {
                let whom = &self.phones[whom];
                self.phones[who].meets(&whom.id, whom.identity().await).await;
            }
            Op::Confirm(who, whom) => {
                let (phone, whom) = (&self.phones[self.whoever(who, CLOSED_ONE)], &self.phones[whom]);
                phone.confirms(&whom.id, whom.identity().await).await;
            }
            Op::Operator(which, does) => self.operate(which, &does).await,
            Op::Crowd(which, stays) => {
                let space = &self.spaces[which];
                for guest in &self.world.crowd {
                    if guest.join_via(space, &[]).await.is_err() {
                        let _ = guest.knock(space, &[], None).await;
                    }
                }
                for guest in self.world.crowd.iter().filter(|_| !stays) {
                    let _ = guest.leave(space).await;
                }
            }
            Op::Fetch(who) => self.phones[who].fetch().await,
            Op::Handle(who, items) => {
                for _ in 0..items {
                    self.phones[who].handle().await;
                }
            }
            Op::Tick(who) => drop(self.phones[who].tick().await),
            Op::Recall(who) => drop(self.phones[who].recall().await),
            Op::BackUp(who) => self.phones[who].back_up().await,
            Op::Network(who, is_there) => self.phones[who].link.set_down(!is_there),
            Op::Trouble(who, after, how) => self.phones[who].link.fail_after(u32::from(after), how),
            Op::FullDisk(who) => self.phones[who].archive.fail_next_commit(),
            Op::Close(who, others, is_done) => {
                self.phones[who].link.app.close_after(u32::from(others), is_done);
            }
            Op::Reconcile => drop(self.world.reconcile()),
            Op::Wait(seconds) => {
                let until = Duration::from_secs(u64::from(seconds));
                self.wait(self.world.clock.now().saturating_add(until)).await;
            }
            Op::Settle => self.settle().await,
            Op::Restart(..) | Op::NewPhone(..) | Op::Both(..) => unreachable!("nothing else happens meanwhile"),
        }
    }

    /// The user of `phone` sends the invitations that `whom` waits for.
    async fn complete(&self, phone: &Phone, space: &RoomId, whom: &UserId) {
        let users = std::slice::from_ref(whom);
        let complete = phone.engine.complete_invites(space, users, &());
        phone.lets_in(space, whom, self.identity(whom).await, complete).await;
    }

    /// The encryption identity of one of [`PEOPLE`]. The others have none.
    async fn identity(&self, id: &UserId) -> Option<MasterKey> {
        let phone = self.phones.iter().find(|phone| phone.id == *id)?;
        Some(phone.identity().await)
    }

    fn phone_of(&self, id: &UserId) -> &Phone {
        self.phones.iter().find(|phone| phone.id == *id).unwrap()
    }

    fn whoever_waits(&self) -> Option<&Phone> {
        self.phones.iter().find(|theirs| {
            let mut spaces = self
                .phones
                .iter()
                .flat_map(|phone| self.spaces.iter().map(move |space| (phone, space)));
            spaces.any(|(phone, space)| phone.sees_to(space, &theirs.id))
        })
    }

    fn whoever(&self, who: Who, which: Which) -> Who {
        let owns = |phone: &Phone| {
            let view = phone.engine.view(&self.spaces[which]);
            view.is_some_and(|view| view.role == Role::Owner && view.state == CommunityState::Member)
        };
        match who {
            WHOEVER_OWNS_IT => self.phones.iter().position(owns).unwrap_or(OWNER),
            _ => who,
        }
    }

    /// The change that `what` stands for; `None` if there is no such channel,
    /// or the picture does not get to the server.
    async fn change(&self, who: Who, which: Which, what: &What) -> Option<Change> {
        let whom = |whom: Who| user(PEOPLE[whom]);
        let channel = |nth: Nth| {
            let view = self.phones[who].engine.view(&self.spaces[which])?;
            let channels = view.channels.iter().cycle();
            Some(channels.clone().nth(nth)?.key.clone())
        };
        let name = |of: &str, name: u8| format!("{of} {name}");
        Some(match *what {
            What::Name(n) => Change::Name(name("读书会", n)),
            What::Description(n) => Change::Description(n.map(|n| name("一起读书", n))),
            What::Picture(false) => Change::Avatar(None),
            What::Picture(true) => {
                let community = self.community(who, which);
                let upload = self.phones[who].uploads(&community, InCommunity::Picture);
                Change::Avatar(Some(upload.await?))
            }
            What::JoinMode(mode) => Change::JoinMode(mode),
            What::Retention(days) => Change::Retention { days },
            What::HistoryVisible(is_visible) => Change::HistoryVisible(is_visible),
            What::FileUploaders(uploaders) => Change::FileUploaders(uploaders),
            What::AddChannel(n) => Change::AddChannel {
                name: name("新书", n)
            },
            What::RenameChannel(nth, n) => Change::RenameChannel {
                key: channel(nth)?,
                name: name("旧书", n),
            },
            What::MoveChannel(nth, position) => Change::MoveChannel {
                key: channel(nth)?,
                position,
            },
            What::RemoveChannel(nth) => Change::RemoveChannel { key: channel(nth)? },
            What::MakeAdmin(who) => Change::MakeAdmin(whom(who)),
            What::RevokeAdmin(who) => Change::RevokeAdmin(whom(who)),
            What::TransferTo(who) => Change::TransferTo(whom(who)),
            What::Mute(who, seconds) => Change::Mute {
                user: whom(who),
                until: self.in_seconds(seconds),
            },
            What::Unmute(who) => Change::Unmute(whom(who)),
            What::MuteAll(is_on) => Change::MuteAll(is_on),
            What::List(n) => Change::List {
                category: "reading".into(),
                tags: vec![name("书", n)],
                lang: "zh".into(),
            },
            What::Unlist => Change::Unlist,
            What::JoinQuestion(n) => Change::JoinQuestion(n.map(|n| name("最近读了什么？", n))),
            What::Dissolve => Change::Dissolve,
        })
    }

    fn in_seconds(&self, seconds: u32) -> Timestamp {
        self.world
            .clock
            .now()
            .saturating_add(Duration::from_secs(u64::from(seconds)))
    }

    /// The operator does something. What does not work changes nothing.
    async fn operate(&self, which: Which, does: &Does) {
        let (service, space) = (&self.world.service, &self.spaces[which]);
        if self.world.communities.with(space, Reconciler::is_over) {
            return;
        }
        // A community does not go on without its owner.
        let owner = self.world.communities.with(space, Reconciler::owner);
        if let Does::Remove(who) | Does::Ban(who) = *does
            && user(PEOPLE[who]) == owner
        {
            return;
        }
        let close = |at| self.world.modules.close_community(space, at);
        let _ = match *does {
            Does::Invite(who) => service.invite(space, &user(PEOPLE[who])).await,
            Does::Remove(who) => service.kick(space, &user(PEOPLE[who]), None).await,
            Does::Ban(who) => service.ban(space, &user(PEOPLE[who]), None).await,
            Does::Unban(who) => service.unban(space, &user(PEOPLE[who]), None).await,
            Does::Close(seconds) => close(Some(self.in_seconds(seconds))),
            Does::Reopen => close(None),
        };
    }

    async fn restart(&mut self, who: Who, reads_all: bool) {
        self.phones[who] = self.phones[who].restarted(&self.world).await;
        self.phones[who].start().await;
        while reads_all && self.phones[who].recall().await {}
    }

    // -- what has to be so ----------------------------------------------------------

    /// What the apps show is what their engines have, unless something is
    /// due.
    fn check(&self) {
        self.check_what_came_in();
        for phone in &self.phones {
            let now = self.world.clock.now();
            if phone.engine.next_deadline().is_some_and(|at| at <= now) {
                continue;
            }
            let followed: Vec<RoomId> = phone.engine.lock().followed.keys().cloned().collect();
            self.check_the_kept_reports(phone);
            let pages = phone.pages.borrow();
            let shown: Vec<RoomId> = pages.keys().cloned().collect();
            assert_eq!(shown, followed, "the communities that {} shows", phone.id);
            let kept = KeptCommunities::read(&*phone.archive, phone.id.clone()).now_or_never();
            let kept = kept.expect("the disk answers at once").unwrap();
            for (space, page) in &*pages {
                let there = Page::of(&phone.engine, space).unwrap();
                assert_eq!(*page, there, "what {} shows is out of date", phone.id);
                let kept = kept.view(space, now).map(of_the_archive);
                assert_eq!(kept, Some(of_the_archive(there.view)), "the archive of {}", phone.id);
            }
        }
    }

    /// The archive has the reports as the engine does.
    fn check_the_kept_reports(&self, phone: &Phone) {
        let kept = Reports::read(&*phone.archive).now_or_never();
        let kept = kept.expect("the disk answers at once").unwrap();
        let inner = phone.engine.lock();
        for f in inner.followed.values() {
            let [there, here] =
                [&kept, &inner.reports].map(|all| (all.sent_in(f, &phone.id), all.received_in(f, &phone.id)));
            assert_eq!(there, here, "the reports in the archive of {}", phone.id);
        }
    }

    /// What the owner and the admins get is what somebody has reported. Who
    /// is reported gets nothing.
    fn check_what_came_in(&self) {
        let mut sent = self.reports.borrow_mut();
        let spaces = || {
            self.phones
                .iter()
                .flat_map(|phone| self.spaces.iter().map(move |space| (phone, space)))
        };
        for (phone, space) in spaces() {
            for report in phone.engine.sent_reports(space) {
                let report = report.report;
                sent.insert(report.report_id.clone(), (phone.id.clone(), report));
            }
        }
        for (phone, space) in spaces() {
            for got in phone.engine.received_reports(space) {
                assert_eq!(
                    sent.get(&got.report.report_id),
                    Some(&(got.reporter.clone(), got.report.clone()))
                );
                assert_eq!(
                    (&got.reported, got.unconfirmed),
                    (&got.report.user_id, false),
                    "{got:?}"
                );
                let concerned = [Some(&got.reporter), got.reported.as_ref()];
                assert!(!concerned.contains(&Some(&phone.id)), "{} has {got:?}", phone.id);
            }
        }
    }

    /// Whether the phone of `theirs` takes reports from the user of `phone`.
    /// It drops those of somebody whom its own user knows by another
    /// encryption identity, and does not ask.
    fn takes_from(&self, theirs: &Phone, phone: &Phone) -> bool {
        let identity = phone
            .identity()
            .now_or_never()
            .expect("the test server answers at once");
        !theirs.doubts(&phone.id, &identity)
    }

    /// Whether a report by the user of `phone` gets to somebody, as things
    /// stand.
    fn can_arrive(&self, phone: &Phone, which: Which, report: &Report) -> bool {
        let (space, view) = (&self.spaces[which], phone.engine.view(&self.spaces[which]));
        if view.is_none_or(|view| view.state != CommunityState::Member) {
            // Their phone does not hear any more who runs the community.
            return false;
        }
        let who_runs_it = self
            .world
            .communities
            .with(space, |community| match community.is_over() {
                true => BTreeSet::new(),
                false => community.who_runs_it(),
            });
        let gets_it = |user: &UserId| *user != phone.id && Some(user) != report.user_id.as_ref();
        who_runs_it
            .iter()
            .any(|user| gets_it(user) && self.can_report(user, which) && self.takes_from(self.phone_of(user), phone))
    }

    /// The users confirm whom their apps ask about, and let in again who
    /// waits for that.
    async fn answer(&self) {
        for _ in 0..10 {
            let mut is_any = false;
            for phone in &self.phones {
                for user in phone.asks_about() {
                    phone.confirms(&user, self.phone_of(&user).identity().await).await;
                    is_any = true;
                }
                for space in &self.spaces {
                    let waiting = phone.engine.waiting(space).unwrap_or_default();
                    for WaitingMember { user_id, .. } in waiting.iter().filter(|it| it.identity_changed) {
                        self.complete(phone, space, user_id).await;
                        is_any = true;
                    }
                }
            }
            if !is_any {
                return;
            }
            self.settle().await;
        }
        panic!("the apps ask again and again");
    }

    /// Nobody waits for the invitations that a phone sees to.
    fn check_who_waits(&self) {
        for (phone, space) in self
            .phones
            .iter()
            .flat_map(|phone| self.spaces.iter().map(move |space| (phone, space)))
        {
            for waiting in phone.engine.waiting(space).unwrap_or_default() {
                let is_seen_to = waiting.continued_here || waiting.identity_changed;
                assert!(!is_seen_to, "{} has {waiting:?}", phone.id);
            }
        }
    }

    /// Everything works again, and whatever was left is done. The users
    /// `answer` what their apps ask, or not.
    fn heal(&self, answer: bool) {
        for phone in &self.phones {
            phone.link.repair();
        }
        let clock = self.world.clock.clone();
        let everything_works = clock.now();
        run(&clock, async {
            let wait = async |days: u64| {
                let until = clock.now().saturating_add(Duration::from_secs(days * 24 * 60 * 60));
                self.wait(until).await;
                self.settle().await;
                // A device that has just synced compares its rooms with the
                // server's list with the next one.
                self.settle().await;
            };
            self.settle().await;
            wait(1).await;
            if answer {
                self.answer().await;
            }
            self.check_the_reports(everything_works, answer);
            wait(1).await;
            if answer {
                self.check_who_waits();
            }
            for days in [5, 30] {
                // For a week a phone tries to get a report to somebody.
                let may_try = |phone: &Phone| {
                    let tries = |which| {
                        let sent = phone.engine.sent_reports(&self.spaces[which]);
                        let mut waiting = sent.iter().filter(|sent| sent.state == SentReportState::Pending);
                        waiting.any(|sent| !self.can_arrive(phone, which, &sent.report))
                    };
                    days == 5 && [OPEN_ONE, CLOSED_ONE].into_iter().any(tries)
                };
                let resting: Vec<&Phone> = self.phones.iter().filter(|phone| !may_try(phone)).collect();
                let requests = || -> Vec<u64> { resting.iter().map(|phone| phone.link.requests()).collect() };
                let before = requests();
                wait(days).await;
                assert_eq!(requests(), before, "the engines come to no rest");
            }
        });
    }

    /// The reports of a week have arrived. Everything has worked `since`
    /// then, for a day. If nobody has an `answer` to what the apps ask, some
    /// are held back.
    fn check_the_reports(&self, since: Timestamp, answer: bool) {
        let day = Duration::from_secs(24 * 60 * 60);
        let both = |phone| [(phone, OPEN_ONE), (phone, CLOSED_ONE)];
        for (phone, which) in self.phones.iter().flat_map(both) {
            let space = &self.spaces[which];
            for sent in phone.engine.sent_reports(space) {
                let report = &sent.report;
                let is_over = report.sent.saturating_add(REPORT_SEEN_TO_FOR) < since.saturating_add(day);
                let is_held_back = |delivery: &ReportDelivery| matches!(delivery, ReportDelivery::HeldBack(_));
                let waits = !answer && sent.recipients.iter().any(|(_, delivery)| is_held_back(delivery));
                if is_over || waits || !self.can_arrive(phone, which, report) {
                    continue;
                }
                assert_eq!(sent.state, SentReportState::Arrived, "{} sent {sent:?}", phone.id);
                for (user, delivery) in &sent.recipients {
                    let runs = |community: &Reconciler| community.has_run_it_since(user, report.sent);
                    let has_run_it = self.can_report(user, which) && self.world.communities.with(space, runs);
                    let theirs = self.phone_of(user);
                    if !has_run_it || theirs.is_new || phone.is_new || !self.takes_from(theirs, phone) {
                        continue;
                    }
                    assert_eq!(*delivery, ReportDelivery::Arrived, "{user} of {sent:?}");
                    let got = theirs.engine.received_reports(space);
                    let has_it = got.iter().any(|got| got.report == *report);
                    assert!(has_it, "{user} has not got {report:?}");
                }
            }
        }
    }

    /// Every phone shows what is so.
    fn check_the_end(&mut self) {
        self.check();
        let before: Vec<Vec<Option<Page>>> = self.compare_with_the_server();
        let clock = self.world.clock.clone();
        for who in 0..PEOPLE.len() {
            run(&clock, self.restart(who, true));
        }
        for (phone, before) in self.phones.iter().zip(before) {
            for (space, before) in self.spaces.iter().zip(before) {
                let after = Page::of(&phone.engine, space).map(plain);
                assert_eq!(after, before, "{} after a restart", phone.id);
            }
        }
        run(&clock, self.settle());
        self.compare_with_the_server();
        run(&clock, self.check_the_pictures());
    }

    /// The server has the pictures that show in the communities, and none
    /// that shows no more.
    async fn check_the_pictures(&self) {
        for (which, space) in self.spaces.iter().enumerate() {
            if self.world.communities.with(space, Reconciler::is_over) {
                // Their server deletes them all.
                continue;
            }
            let (owners, state) = self
                .world
                .communities
                .with(space, |community| (community.owners(), community.state(space)));
            let owner = self.phone_of(owners.last().unwrap());
            let files = owner.kept_pictures(&self.community(OWNER, which)).await;
            let shown = state.values().filter_map(|event| {
                let (used_for, field) = match event.event_type.as_str() {
                    "m.room.avatar" => (InCommunity::Picture, "url"),
                    "m.room.member" => (InCommunity::MemberPicture, "avatar_url"),
                    _ => return None,
                };
                Some((event.content[field].as_str()?, used_for))
            });
            let mut shown: BTreeMap<&str, InCommunity> = shown.collect();
            let mut kept: BTreeMap<&str, InCommunity> = BTreeMap::new();
            for file in files.iter().filter(|file| file.event_id.is_some()) {
                let of = &state[&("m.room.member".to_owned(), file.user_id.to_string())];
                let is_out = membership(&of.content) != Some(Membership::Join);
                if is_out && self.phone_of(&file.user_id).has_had(space, &file.claim_id).await {
                    // It is there when they come back.
                    continue;
                }
                kept.insert(file.uri.as_str(), file.used_for.clone());
            }
            if owners.iter().any(|owner| self.phone_of(owner).is_new) {
                // Nobody but the phone before it knew of the picture of the
                // community that it was about to see to.
                shown.retain(|_, used_for| *used_for != InCommunity::Picture);
                kept.retain(|_, used_for| *used_for != InCommunity::Picture);
            }
            assert_eq!(kept, shown, "the pictures of {space}");
        }
    }

    /// Compares what every phone shows with what is so on the server, and
    /// gives it.
    fn compare_with_the_server(&self) -> Vec<Vec<Option<Page>>> {
        let shown = self.phones.iter().map(|phone| {
            let pages = self.spaces.iter().map(|space| {
                let page = Page::of(&phone.engine, space).map(plain);
                match self
                    .world
                    .communities
                    .with(space, |community| self.truth(community, phone))
                {
                    Truth::Member(truth) => assert_eq!(page.as_ref(), Some(&*truth), "{}", phone.id),
                    Truth::Other(mut ways) => {
                        if !phone.knows_the_operator(space) {
                            ways = ways.into_iter().map(by_somebody).collect();
                        }
                        let shown = page.as_ref().map(|page| (page.view.state, page.view.reason.clone()));
                        let is_right = match &shown {
                            Some(shown) => ways.contains(shown),
                            None => !phone.known.borrow().contains(space),
                        };
                        assert!(is_right, "{} shows {shown:?} for {ways:?}", phone.id);
                    }
                }
                page
            });
            pages.collect()
        });
        shown.collect()
    }

    /// What the phone has to show of `community`.
    fn truth(&self, community: &Reconciler, phone: &Phone) -> Truth {
        let (space, me) = (&community.space, &phone.id);
        if let Some(end) = &community.end {
            let at = [None, Some(end.dissolved), Some(end.at)];
            let mut ways = Vec::from(at.map(|at| (CommunityState::Dissolved { at }, None)));
            if let Some(also) = end.also {
                // The operator's scheduled close wrote over the time the owner
                // dissolved it by hand; the owner's phone may still show theirs.
                ways.push((CommunityState::Dissolved { at: Some(also) }, None));
            }
            // Whoever was not in, nor waiting, may not have heard of it.
            let own = end.others.get(me);
            ways.extend(own.map(|own| how_it_stands(own, me)).unwrap_or_default());
            if !community.has(space) {
                // A phone that was off until the server forgot the community
                // does not hear how the invitation or the application ended.
                let before = own.and_then(|own| own.before.as_deref());
                let before = std::iter::successors(before, |it| it.before.as_deref());
                let waited = before.take_while(|it| matches!(it.membership, Membership::Invite | Membership::Knock));
                ways.extend(waited.flat_map(|it| ways_of(it, me)));
            }
            if end.applicants.contains(me) && (*me == user(PEOPLE[CAROL]) || !community.has(space)) {
                // Their app takes a pending application back when it is over by
                // then and the phone did not hear how it ended: from another
                // server, or once the community's server has forgotten it.
                ways.push((CommunityState::Left, None));
            }
            return Truth::Other(ways);
        }
        let people = reconciler::people(&community.timeline(space));
        let Some(own) = people.get(me) else {
            return Truth::Other(Vec::new());
        };
        if own.membership != Membership::Join {
            return Truth::Other(how_it_stands(own, me));
        }
        let state: Vec<RoomEvent> = community.state(space).into_values().collect();
        let read = read_space(space, &state);
        let (nickname, own_avatar) = (own.name(), own.picture());
        let shown = phone.engine.view(space).expect("a member's phone shows the community");
        let shown_as = |room: &RoomId| {
            let mut channels = shown.channels.iter();
            let channel = channels.find(|channel| channel.room.as_ref() == Some(room));
            channel.map(|channel| channel.access)
        };
        let rooms = community.rooms().into_values();
        let channels = rooms.filter_map(|room| {
            let there = reconciler::people(&community.timeline(room)).remove(me)?;
            if there.membership == Membership::Join {
                assert_eq!(there.name(), nickname, "how {me} goes by in {room}");
                assert_eq!(there.picture(), own_avatar, "how {me} looks in {room}");
            }
            if !is_in(Some(there.membership)) {
                let left_since = there.event.sender == *me && there.event.origin_server_ts >= own.entered;
                // A new phone does not hear of that.
                let waits = matches!(shown_as(room), Some(ChannelAccess::Waiting { .. }));
                if !left_since || phone.is_new && waits {
                    // The server lets them in again.
                    return None;
                }
            }
            let joined_via = match there.was_invited {
                true => JoinedVia::Invitation,
                false => JoinedVia::Reconciler,
            };
            // A new phone can take a change of the name for when it joined,
            // and may learn it is in a channel from the current state alone,
            // which does not say when: then it shows no join time at all. Both
            // stand for a channel whose history it sees only since it joined.
            let since = there.entered..=there.event.origin_server_ts;
            let shown_join = match shown_as(room) {
                Some(ChannelAccess::Joined {
                    history: HistoryAccess::SinceJoined { joined_at, .. },
                }) => Some(joined_at),
                _ => None,
            };
            let joined_at = match shown_join {
                Some(Some(at)) if phone.is_new && since.contains(&at) => Some(at),
                Some(None) if phone.is_new => None,
                _ => Some(there.entered),
            };
            let state = ChannelState {
                membership: Some(there.membership),
                joined_at,
                joined_via,
            };
            Some((room.clone(), state))
        });
        let mut banned = view::banned(&read, me);
        for account in &mut banned {
            // A ban does not say how they went by, but whoever saw them can.
            let shown = phone.engine.banned(space).unwrap_or_default();
            let shown = shown.into_iter().find(|shown| shown.user_id == account.user_id);
            let shown = shown.and_then(|shown| shown.display_name);
            let names = std::iter::successors(people.get(&account.user_id), |it| it.before.as_deref());
            if names.filter_map(There::name).any(|name| Some(&name) == shown.as_ref()) {
                account.display_name = shown;
            }
        }
        let now = self.world.clock.now();
        let context = view::Context {
            now,
            server_reachable: true,
        };
        let server = &shown.community.server_name;
        let view = view::compute(&shown.community, &read, me, &channels.collect(), &context);
        let page = Page {
            view: CommunityView {
                nickname,
                own_avatar,
                ..view
            },
            members: view::members(&read, me, server, now, |_| String::new()),
            applications: view::applications(&read, me),
            waiting: view::waiting(&read, me, |_| None),
            banned,
            sent: Vec::new(),
            received: Vec::new(),
        };
        Truth::Member(Box::new(plain(page)))
    }
}

/// What a phone has to show of a community.
enum Truth {
    /// All of it.
    Member(Box<Page>),
    /// One of these, for somebody who is not in it. If they never were, as
    /// far as this phone knows, it can also show nothing.
    Other(Vec<Way>),
}

/// How somebody is out of a community or waits to come in, and what reason
/// they were given.
type Way = (CommunityState, Option<String>);

/// `way` on a phone that does not know which account the operator uses.
fn by_somebody((state, reason): Way) -> Way {
    let by_operator = false;
    let state = match state {
        CommunityState::Removed { .. } => CommunityState::Removed { by_operator },
        CommunityState::Banned { .. } => CommunityState::Banned { by_operator },
        other => other,
    };
    (state, reason)
}

/// How it can stand with the account `me` that is not in a community, as far
/// as its phone can know.
fn how_it_stands(own: &There, me: &UserId) -> Vec<Way> {
    let mut ways = ways_of(own, me);
    if *me == user(PEOPLE[CAROL]) {
        // Another server hears little of somebody who is not in: the phone
        // may be behind, or its user has left in the meantime.
        let before = std::iter::successors(own.before.as_deref(), |it| it.before.as_deref());
        let since = before.take_while(|it| it.membership != Membership::Join);
        ways.extend(since.flat_map(|it| ways_of(it, me)));
        ways.push((CommunityState::Left, None));
    }
    ways
}

fn reason_of(event: &RoomEvent) -> Option<String> {
    event.content["reason"].as_str().map(str::to_owned)
}

/// How it stands with the account `me` that is not in a community.
fn ways_of(own: &There, me: &UserId) -> Vec<Way> {
    let (itself, by_operator) = (own.event.sender == *me, own.event.sender == user(SERVICE));
    let reason = reason_of(&own.event);
    let before = own.before.as_deref();
    let was = before.map(|before| before.membership);
    match own.membership {
        Membership::Join => vec![(CommunityState::Member, None)],
        Membership::Invite => vec![(CommunityState::Invited, None)],
        Membership::Knock => vec![(CommunityState::Applied, None)],
        Membership::Ban => {
            let bans = match *me == user(PEOPLE[CAROL]) {
                // Another server does not hear that somebody banned them again.
                true => &own.with_this[..],
                false => std::slice::from_ref(&own.event),
            };
            let bans = bans.iter().map(|ban| {
                let by_operator = ban.sender == user(SERVICE);
                (CommunityState::Banned { by_operator }, reason_of(ban))
            });
            bans.collect()
        }
        Membership::Leave if itself => {
            // Having left by their own hand, their phone shows `Left`. If they
            // were only waiting and the app closed before that took on the
            // screen, it keeps what it last showed and, having left, no longer
            // syncs the space to hear otherwise.
            let mut ways = vec![(CommunityState::Left, None)];
            if let Some(before) = before.filter(|it| matches!(it.membership, Membership::Invite | Membership::Knock)) {
                ways.extend(ways_of(before, me));
            }
            ways
        }
        Membership::Leave => match (was, before) {
            // Whose ban is lifted is out as before it, or by it. They can have
            // left before they heard of it, for all that this phone knows.
            (Some(Membership::Ban), Some(ban)) => {
                let out = There {
                    membership: Membership::Leave,
                    ..ban.clone()
                };
                let out = match &ban.before {
                    Some(before) if before.membership == Membership::Leave => before,
                    _ => &out,
                };
                let mut ways = ways_of(out, me);
                ways.push((CommunityState::Left, None));
                if ban.takes_back_an_approval() {
                    // Their phone need not have heard of that before the ban.
                    ways.push((CommunityState::Rejected, reason_of(&ban.event)));
                }
                ways
            }
            (Some(Membership::Knock), _) => vec![(CommunityState::Rejected, reason)],
            (Some(Membership::Invite), _) => vec![(CommunityState::Left, None)],
            _ => vec![(CommunityState::Removed { by_operator }, reason)],
        },
    }
}

/// Whether an app shows `hint` for what it has found out, or done, since it
/// was opened.
fn of_this_run(hint: &Hint) -> bool {
    matches!(
        hint,
        Hint::ServiceDevice | Hint::Outsiders { .. } | Hint::ServerUnreachable | Hint::ChangeRejected { .. }
    )
}

/// What the archive has of `view`.
fn of_the_archive(mut view: CommunityView) -> CommunityView {
    view.actions.clear();
    // It has no applicants, and nothing that counts until the app ends.
    view.applications = 0;
    view.hints.retain(|hint| !of_this_run(hint));
    if let Some(by) = &mut view.invited_by {
        by.handle.clear();
    }
    view
}

/// `page` without what differs from phone to phone, and from one start of
/// the app to the next.
fn plain(mut page: Page) -> Page {
    // What becomes of these is a matter between the phones.
    page.sent.clear();
    page.received.clear();
    if page.view.state != CommunityState::Member {
        // The archive has only some of those who were members with them.
        page.members.clear();
    }
    let view = &mut page.view;
    view.hints.retain(|hint| !of_this_run(hint));
    if let Some(by) = &mut view.invited_by {
        by.handle.clear();
    }
    for channel in &mut view.channels {
        if let ChannelAccess::Joined { history } = &mut channel.access
            && let HistoryAccess::SinceJoined { reason, .. } = history
            && *reason == SinceJoinedReason::WithoutHistoryKeys
        {
            *history = HistoryAccess::Full;
        }
    }
    for member in &mut page.members {
        member.handle.clear();
    }
    page.members.sort_by_key(|member| format!("{member:?}"));
    for member in &mut page.waiting {
        member.continued_here = false;
        member.identity_changed = false;
    }
    page
}

/// 128 cases in CI; `PROPTEST_CASES` asks for more.
fn config() -> ProptestConfig {
    let cases = std::env::var("PROPTEST_CASES")
        .ok()
        .and_then(|cases| cases.parse().ok());
    ProptestConfig {
        cases: cases.unwrap_or(128),
        ..ProptestConfig::default()
    }
}

proptest! {
    #![proptest_config(config())]

    #[test]
    fn every_phone_shows_what_is_so_in_the_end(
        ops in prop::collection::vec(op(), 1..60),
        answer in any::<bool>(),
    ) {
        let mut run = Run::new();
        for op in ops {
            run.step(op);
            run.check();
        }
        run.heal(answer);
        run.check_the_end();
    }
}
