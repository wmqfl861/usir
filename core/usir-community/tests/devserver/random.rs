// SPDX-License-Identifier: AGPL-3.0-only

//! The engine under everything at once, as in its random test
//! (`src/engine/tests/random.rs`), but on the real servers: what they do
//! otherwise than the test server only shows here. People on both servers are
//! in two communities, or out of them, and do what they like in any order,
//! while phones are off, start again or are replaced.
//!
//! In the end every phone has to show what is so: of a community that the
//! account is in the same as a phone that logs in only then, and of the
//! others how the account stands there. What was said meanwhile, whoever is
//! in the channel can read, also who came later. What is said then, they can
//! read too, and nobody else gets.
//!
//! One run is one seed, which it prints. `USIR_RANDOM_SEED` runs it again,
//! though the servers are never as fast twice, and `USIR_RANDOM_OPS` says how
//! much happens.

use std::cell::RefCell;
use std::collections::BTreeMap;

use usir_community::{Application, BannedAccount, MemberEntry, WaitingMember};

use super::*;

/// Which of the people: the owner and two others on the first server, of whom
/// the last only looks on, and two on the second.
type Who = usize;
const OWNER: Who = 0;
const PEOPLE: usize = 4;

/// An open community, and one that asks for approval.
type Which = usize;
const OPEN_ONE: Which = 0;

/// What somebody does next.
#[derive(Clone, Copy, Debug)]
enum Op {
    /// They join, accept an invitation, or apply.
    Enter,
    Leave,
    /// They let the first applicant in.
    Approve,
    Reject,
    Invite,
    /// They send the invitations that somebody waits for.
    Complete,
    Remove,
    Ban,
    Unban,
    Change,
    Nickname,
    Report,
    /// They say something in every channel of the community.
    Say,
    /// Their phone is off, or on again.
    Off,
    On,
    /// The app starts again.
    Restart,
    BackUp,
    /// Another phone takes the place of theirs, with the last backup.
    NewPhone,
    /// Nothing, for as long as the servers take for most things.
    Rest,
}

impl Op {
    fn is_in_the_app(self) -> bool {
        !matches!(
            self,
            Self::Off | Self::On | Self::Restart | Self::BackUp | Self::NewPhone
        )
    }
}

/// Each as often as it stands here.
const OPS: &[Op] = &[
    Op::Enter,
    Op::Enter,
    Op::Enter,
    Op::Enter,
    Op::Enter,
    Op::Enter,
    Op::Leave,
    Op::Leave,
    Op::Approve,
    Op::Approve,
    Op::Approve,
    Op::Approve,
    Op::Reject,
    Op::Invite,
    Op::Invite,
    Op::Complete,
    Op::Remove,
    Op::Ban,
    Op::Unban,
    Op::Change,
    Op::Change,
    Op::Change,
    Op::Change,
    Op::Change,
    Op::Change,
    Op::Nickname,
    Op::Nickname,
    Op::Report,
    Op::Say,
    Op::Say,
    Op::Say,
    Op::Say,
    Op::Off,
    Op::On,
    Op::On,
    Op::Restart,
    Op::BackUp,
    Op::NewPhone,
    Op::Rest,
    Op::Rest,
];

/// Somebody with their phone.
struct Person {
    /// Not there while it starts again.
    device: Option<Device>,
    is_off: bool,
    /// When this phone was set up.
    since: Timestamp,
    /// What the last backup of it has.
    backup: Vec<(String, Vec<u8>)>,
    /// The communities that this phone has shown the account in, or as an
    /// applicant: these stay.
    known: BTreeSet<Which>,
}

impl Person {
    fn phone(&self) -> &Device {
        self.device.as_ref().expect("a phone")
    }
}

/// Something that somebody said in a channel meanwhile.
struct Said {
    room: RoomId,
    event: EventId,
    at: Timestamp,
}

struct Run {
    world: World,
    rng: SeededRng,
    people: Vec<Person>,
    /// Is a member of both communities all the time, and does nothing.
    witness: Device,
    communities: [CommunityRef; 2],
    said: RefCell<Vec<Said>>,
}

impl Run {
    async fn new(seed: u64) -> Self {
        let world = World::new();
        let mut people = Vec::new();
        for who in 0..PEOPLE {
            let server = if who < 2 { &world.first } else { &world.second };
            let device = world.device(server).await;
            device.cross_sign().await;
            people.push(Person {
                device: Some(device),
                is_off: false,
                since: DevClock.now(),
                backup: Vec::new(),
                known: BTreeSet::new(),
            });
        }
        let witness = world.device(&world.first).await;
        witness.cross_sign().await;
        let owner = people[OWNER].phone();
        let open = owner.creates("开放的读书会", JoinMode::Open).await;
        owner
            .until(&open.space_id, "the default channels", settled(owner))
            .await;
        witness.engine.join(open.clone()).await.expect("join");
        let (closed, _) = approval_community(owner, "要审核的读书会").await;
        approve(owner, &witness, &closed, "我只看看").await;
        Self {
            world,
            rng: SeededRng::new(seed),
            people,
            witness,
            communities: [open, closed],
            said: RefCell::default(),
        }
    }

    fn below(&self, end: usize) -> usize {
        let end = u64::try_from(end).expect("a small number");
        usize::try_from(self.rng.next_u64() % end).expect("a small number")
    }

    /// Whether that happens, once in `n` times.
    fn once_in(&self, n: usize) -> bool {
        self.below(n) == 0
    }

    /// The accounts of everybody, by who they are.
    fn id(&self, who: Who) -> UserId {
        self.people[who].phone().id.clone()
    }

    /// Whoever has a say in the community, mostly.
    fn admin(&self, which: Which) -> Who {
        let space = &self.communities[which].space_id;
        let is_owner = |who: &Who| {
            let view = self.people[*who].phone().engine.view(space);
            view.is_some_and(|view| view.role == Role::Owner && view.state == CommunityState::Member)
        };
        match self.once_in(4) {
            true => self.below(PEOPLE),
            false => (0..PEOPLE).find(is_owner).unwrap_or(OWNER),
        }
    }

    /// Somebody who is in the community.
    fn member(&self, which: Which) -> Who {
        let space = &self.communities[which].space_id;
        let is_in = |who: &Who| {
            let view = self.people[*who].phone().engine.view(space);
            view.is_some_and(|view| view.state == CommunityState::Member)
        };
        let members: Vec<Who> = (0..PEOPLE).filter(is_in).collect();
        // The owner's phone may be a new one, which shows nothing yet.
        match members.len() {
            0 => OWNER,
            n => members[self.below(n)],
        }
    }

    /// What somebody does next.
    fn next(&self) -> (Who, Which, Op) {
        let op = OPS[self.below(OPS.len())];
        let which = usize::from(!self.once_in(3));
        let who = match op {
            Op::Approve | Op::Reject | Op::Invite | Op::Complete | Op::Remove | Op::Ban | Op::Unban | Op::Change => {
                self.admin(which)
            }
            Op::Say => self.member(which),
            _ => self.below(PEOPLE),
        };
        println!("{} {op:?} {which}", self.id(who));
        (who, which, op)
    }

    async fn step(&mut self) {
        let (who, which, op) = self.next();
        match op {
            Op::Off => self.people[who].is_off = true,
            Op::On => self.people[who].is_off = false,
            Op::BackUp => self.people[who].backup = self.people[who].phone().backup().await,
            Op::Restart => {
                let device = self.people[who].device.take().expect("a phone");
                let device = device.restart().await;
                device.begins().await;
                self.people[who].device = Some(device);
            }
            Op::NewPhone => self.changes_phones(who).await,
            _ => {
                // Somebody else does something at the same time, or not.
                let (other, there, also) = self.next();
                let also = async {
                    if other != who && also.is_in_the_app() {
                        self.acts(other, there, also).await;
                    }
                };
                futures::join!(self.acts(who, which, op), also);
            }
        }
        let on = self.people.iter().filter(|person| !person.is_off);
        let attentive = on.filter(|_| !self.once_in(3)).map(|person| person.phone().step());
        join_all(attentive.collect::<Vec<_>>()).await;
        self.note_what_shows();
    }

    fn note_what_shows(&mut self) {
        for person in &mut self.people {
            let engine = &person.device.as_ref().expect("a phone").engine;
            for (which, community) in self.communities.iter().enumerate() {
                let state = engine.view(&community.space_id).map(|view| view.state);
                if matches!(state, Some(CommunityState::Member | CommunityState::Applied)) {
                    person.known.insert(which);
                }
            }
        }
    }

    async fn changes_phones(&mut self, who: Who) {
        let person = &self.people[who];
        let old = person.phone();
        let keys = old.matrix.export_private_keys().await.expect("the identity");
        let phone = self.world.new_phone(old, person.backup.clone()).await;
        phone.matrix.import_private_keys(&keys).await.expect("the identity");
        old.matrix.log_out().await.expect("the old phone is gone");
        self.people[who].device = Some(phone);
        self.people[who].since = DevClock.now();
        self.people[who].known.clear();
        self.people[who].is_off = false;
    }

    /// What the user does with the app, which gets what is new meanwhile.
    async fn does<T>(&self, who: Who, work: impl Future<Output = usir_types::Result<T>>) -> Option<T> {
        let device = self.people[who].phone();
        let mut work = pin!(work);
        let done = loop {
            match select(work.as_mut(), pin!(device.step())).await {
                Either::Left((done, step)) => {
                    // Cut short, it could lose what the sync brought.
                    step.await;
                    break done;
                }
                Either::Right(((), _)) => {}
            }
        };
        match done {
            Ok(done) => Some(done),
            Err(e) => {
                println!("    {:?} {}", e.kind, e.code);
                assert!(e.kind != ErrorKind::Internal, "{e:?}");
                None
            }
        }
    }

    async fn acts(&self, who: Who, which: Which, op: Op) {
        if self.people[who].is_off {
            return;
        }
        let (device, community) = (self.people[who].phone(), &self.communities[which]);
        let (engine, space) = (&device.engine, &community.space_id);
        let whom = self.id(self.below(PEOPLE));
        match op {
            Op::Enter => {
                let state = engine.view(space).map(|view| view.state);
                if state == Some(CommunityState::Applied) {
                    // The app does not offer it.
                    return;
                }
                let joins = which == OPEN_ONE || state == Some(CommunityState::Invited);
                match joins {
                    true => self.does(who, engine.join(community.clone())).await,
                    false => {
                        self.does(who, engine.apply(community.clone(), Some("想一起读书")))
                            .await
                    }
                };
            }
            Op::Leave => drop(self.does(who, engine.leave(space)).await),
            Op::Approve | Op::Reject => {
                let applications = engine.applications(space).unwrap_or_default();
                let Some(applicant) = applications.first().map(|it| &it.user_id) else {
                    return;
                };
                if matches!(op, Op::Approve) {
                    self.does(who, engine.approve(space, applicant, &())).await;
                } else {
                    self.does(who, engine.reject(space, applicant, Some("人满了"))).await;
                }
            }
            Op::Invite => drop(self.does(who, engine.invite(space, &whom, &())).await),
            Op::Complete => {
                let waiting = engine.waiting(space).unwrap_or_default();
                let users: Vec<UserId> = waiting.into_iter().map(|it| it.user_id).collect();
                self.does(who, engine.complete_invites(space, &users, &())).await;
            }
            Op::Remove => drop(self.does(who, engine.remove(space, &whom, Some("刷屏"))).await),
            Op::Ban => drop(self.does(who, engine.ban(space, &whom, Some("发广告"))).await),
            Op::Unban => {
                let banned = engine.banned(space).unwrap_or_default();
                if let Some(banned) = banned.first() {
                    self.does(who, engine.unban(space, &banned.user_id)).await;
                }
            }
            Op::Change => {
                if let Some(change) = self.change(device, space, whom) {
                    println!("    {change:?}");
                    self.does(who, engine.change(space, change)).await;
                }
            }
            Op::Nickname => {
                let name = (!self.once_in(3)).then(|| format!("书友 {}", self.below(3)));
                self.does(who, engine.set_nickname(space, name.as_deref())).await;
            }
            Op::Report => {
                let target = ReportTarget::Member(whom);
                let report = engine.report(space, &target, ReportReason::Spam, None);
                self.does(who, report).await;
            }
            Op::Say => {
                for room in engine.view(space).map(|view| in_channels(&view)).unwrap_or_default() {
                    let at = DevClock.now();
                    let content = json!({ "msgtype": "m.text", "body": "大家好" });
                    let sent = device.matrix.send_message(&room, "m.room.message", content);
                    if let Some(event) = self.does(who, sent).await {
                        self.said.borrow_mut().push(Said { room, event, at });
                    }
                }
            }
            Op::Rest => {
                let rest = async {
                    DevClock.sleep(Duration::from_secs(2)).await;
                    Ok(())
                };
                self.does(who, rest).await;
            }
            Op::Off | Op::On | Op::Restart | Op::BackUp | Op::NewPhone => unreachable!("not in the app"),
        }
    }

    /// Something that an admin can change; `None` for a channel that is not
    /// there.
    fn change(&self, device: &Device, space: &RoomId, whom: UserId) -> Option<Change> {
        let some_channel = || {
            let channels = device.engine.view(space)?.channels;
            let keys: Vec<String> = channels.into_iter().map(|channel| channel.key).collect();
            (!keys.is_empty()).then(|| keys[self.below(keys.len())].clone())
        };
        let n = self.below(3);
        Some(match self.below(20) {
            0 => Change::Name(format!("读书会 {n}")),
            1 => Change::Description((n > 0).then(|| format!("一起读书 {n}"))),
            2 => Change::JoinMode([JoinMode::Open, JoinMode::Approval, JoinMode::Invite][n]),
            3 => Change::Retention { days: [7, 30, 365][n] },
            4 => Change::HistoryVisible(n > 0),
            5 => Change::FileUploaders([FileUploaders::Members, FileUploaders::Admins][n % 2]),
            6..8 => Change::AddChannel {
                name: format!("新书 {n}"),
            },
            8 => Change::RenameChannel {
                key: some_channel()?,
                name: format!("旧书 {n}"),
            },
            9 => Change::MoveChannel {
                key: some_channel()?,
                position: n,
            },
            10 => Change::RemoveChannel { key: some_channel()? },
            11..14 => Change::MakeAdmin(whom),
            14 => Change::RevokeAdmin(whom),
            15 => Change::TransferTo(whom),
            16 => Change::Mute {
                user: whom,
                until: DevClock.now().saturating_add(Duration::from_secs(24 * 60 * 60)),
            },
            17 => Change::Unmute(whom),
            18 => Change::MuteAll(n == 0),
            _ => Change::JoinQuestion((n > 0).then(|| format!("最近读了什么？ {n}"))),
        })
    }

    // -- what has to be so ----------------------------------------------------

    /// All phones are on until every one shows what is so.
    async fn check(&mut self) {
        let mut fresh = Vec::new();
        for person in &mut self.people {
            person.is_off = false;
            let phone = self.world.another_device(person.phone()).await;
            phone.begins().await;
            fresh.push(phone);
        }
        let deadline = DevClock.now().saturating_add(STEP);
        let mut times_right = 0;
        while times_right < 3 {
            let phones = self.people.iter().map(Person::phone).chain(&fresh);
            join_all(phones.chain([&self.witness]).map(Device::step)).await;
            self.note_what_shows();
            match self.what_is_wrong(&fresh).await {
                None => times_right += 1,
                Some(wrong) => {
                    times_right = 0;
                    assert!(DevClock.now() < deadline, "{wrong}");
                }
            }
        }
        for phone in fresh {
            phone.matrix.log_out().await.expect("it was only for this");
        }
        self.check_what_is_said().await;
        self.check_what_was_said().await;
    }

    /// The first thing that a phone does not show as it is.
    async fn what_is_wrong(&self, fresh: &[Device]) -> Option<String> {
        for (which, community) in self.communities.iter().enumerate() {
            let space = &community.space_id;
            let space_server = self.witness.id.server_name();
            let state = self.witness.matrix.room_state(space).await.expect("a member may ask");
            let entry = |id: &UserId| {
                let mut state = state.iter();
                state.find(|event| {
                    event.event_type == "m.room.member" && event.state_key.as_deref() == Some(id.as_str())
                })
            };
            for (person, fresh) in self.people.iter().zip(fresh) {
                let phone = person.phone();
                let shown = Page::of(phone, space);
                let waiting = phone.engine.waiting(space).unwrap_or_default();
                if let Some(waiting) = waiting.iter().find(|it| it.continued_here) {
                    return Some(format!("{} is still inviting {waiting:?}", phone.id));
                }
                let entry = entry(&phone.id);
                let membership = entry.and_then(|event| event.content["membership"].as_str());
                if membership == Some("join") {
                    let there = Page::of(fresh, space);
                    // An account on another server than the community's may
                    // show itself invited on a fresh login right after it
                    // joined across servers, when its join and an invitation
                    // of it crossed: its own server then reports it as
                    // invited. It is really joined, as the community's server
                    // says, and accepting the invitation again settles it.
                    let invited_across = phone.id.server_name() != space_server
                        && there
                            .as_ref()
                            .is_some_and(|page| page.view.state == CommunityState::Invited);
                    if !invited_across && (shown.is_none() || shown != there) {
                        return Some(format!("{} shows {shown:#?}\na new phone {there:#?}", phone.id));
                    }
                    continue;
                }
                let state = shown.map(|page| page.view.state);
                let itself = entry.is_some_and(|event| event.sender == phone.id);
                let is_right = match (&state, membership) {
                    (None, None | Some("leave" | "ban")) => !person.known.contains(&which),
                    (None, _) => false,
                    // Another server hears nothing of somebody who is out. How
                    // an application ended, the phone hears that they had then.
                    (Some(state), Some("leave" | "ban")) if phone.id.server_name() != space_server => {
                        let is_later = entry.is_some_and(|event| event.origin_server_ts < person.since);
                        state.is_out() || (is_later && *state == CommunityState::Applied)
                    }
                    (Some(state), _) => stands(state, membership, itself),
                };
                if !is_right {
                    return Some(format!("{} shows {state:?} for {entry:?}", phone.id));
                }
            }
        }
        None
    }

    /// What the owner says, everybody in the channel can read, and nobody else
    /// gets.
    async fn check_what_is_said(&self) {
        for community in &self.communities {
            let space = &community.space_id;
            let view = |device: &Device| device.engine.view(space);
            let phones = || self.people.iter().map(Person::phone).chain([&self.witness]);
            let owns_it = |device: &&Device| view(device).is_some_and(|view| view.role == Role::Owner);
            let owner = phones().find(owns_it).expect("somebody owns it");
            let said = owner.say_in_each(&view(owner).expect("it does"), "大家好").await;
            let read = phones().map(async |device| {
                let channels = view(device).map(|view| view.channels).unwrap_or_default();
                let is_in = |room: &RoomId| {
                    let mut channels = channels.iter();
                    channels.any(|c| c.room.as_ref() == Some(room) && matches!(c.access, ChannelAccess::Joined { .. }))
                };
                let (theirs, others): (Vec<_>, Vec<_>) = said.iter().cloned().partition(|(room, _)| is_in(room));
                device.reads_on(&theirs).await;
                assert_eq!(device.got(&others), 0, "{} is not in there", device.id);
            });
            join_all(read).await;
        }
    }
}

impl Device {
    /// The state of a channel after `event`; `None` when the channel is no
    /// more.
    async fn state_at(&self, room: &RoomId, event: &EventId) -> Option<Vec<Value>> {
        let token = self.matrix.session().expect("logged in").access_token;
        let (room, event) = (encode(room.as_str()), encode(event.as_str()));
        let path = format!("/_matrix/client/v3/rooms/{room}/context/{event}?limit=0");
        let mut context = self.server.get_json(&path, &token).await.ok()?;
        Some(serde_json::from_value(context["state"].take()).expect("the state"))
    }

    async fn can_read(&self, room: &RoomId, event: &EventId) -> bool {
        // Its server fetches what was before it came in.
        self.page_back(room).await;
        let event = self.matrix.event(room, event).await;
        event.is_ok_and(|e| matches!(e.encryption, EventEncryption::Plain | EventEncryption::Decrypted { .. }))
    }
}

/// The channels that somebody is in.
fn in_channels(view: &CommunityView) -> Vec<RoomId> {
    let joined = view
        .channels
        .iter()
        .filter(|c| matches!(c.access, ChannelAccess::Joined { .. }));
    joined.filter_map(|channel| channel.room.clone()).collect()
}

impl Run {
    /// What was said meanwhile, everybody in the channel can read who was in
    /// it then, on the phone that they had then; and whoever came later, as
    /// long as nobody's phone was replaced since: a new one has no keys to
    /// hand on, because this test does not back them up.
    async fn check_what_was_said(&self) {
        let all_since = self.people.iter().map(|person| person.since).max();
        let said = self.said.take();
        let mut read = 0;
        for Said { room, event, at } in &said {
            let Some(then) = self.witness.state_at(room, event).await else {
                continue;
            };
            let is = |what: &str, key: &str, field: &str, value: &str| {
                let mut then = then.iter();
                then.any(|e| e["type"] == what && e["state_key"] == key && e["content"][field] == value)
            };
            let is_for_all = is("m.room.history_visibility", "", "history_visibility", "shared");
            for person in &self.people {
                let phone = person.phone();
                let is_due = match is("m.room.member", phone.id.as_str(), "membership", "join") {
                    true => *at > person.since,
                    false => is_for_all && Some(*at) > all_since,
                };
                let views = self.communities.iter().filter_map(|c| phone.engine.view(&c.space_id));
                if is_due && views.map(|view| in_channels(&view)).any(|rooms| rooms.contains(room)) {
                    phone
                        .until_true("what was said meanwhile", async || phone.can_read(room, event).await)
                        .await;
                    read += 1;
                }
            }
        }
        println!("{} said, {read} read", said.len());
    }
}

/// Whether a phone shows `state` for an account with this last membership,
/// which is not in the community, and set it `itself` or not.
fn stands(state: &CommunityState, membership: Option<&str>, itself: bool) -> bool {
    use CommunityState::{Applied, Banned, Invited, Left, Rejected, Removed};
    match membership {
        Some("invite") => matches!(state, Invited),
        Some("knock") => matches!(state, Applied),
        Some("ban") => matches!(state, Banned { by_operator: false }),
        Some("leave") if itself => matches!(state, Left | Rejected),
        Some("leave") => matches!(state, Left | Rejected | Removed { by_operator: false }),
        _ => matches!(state, Left),
    }
}

/// What the app shows of a community, but for what differs from phone to
/// phone.
#[derive(Debug, PartialEq)]
struct Page {
    view: CommunityView,
    members: BTreeMap<UserId, MemberEntry>,
    applications: Vec<Application>,
    waiting: Vec<WaitingMember>,
    banned: Vec<BannedAccount>,
}

impl Page {
    fn of(device: &Device, space: &RoomId) -> Option<Self> {
        let engine = &device.engine;
        let mut view = engine.view(space)?;
        // What this phone has found out, or done, since the app was opened.
        view.hints.retain(|hint| {
            !matches!(
                hint,
                Hint::ServiceDevice | Hint::Outsiders { .. } | Hint::ServerUnreachable | Hint::ChangeRejected { .. }
            )
        });
        for channel in &mut view.channels {
            if let ChannelAccess::Joined { history } = &mut channel.access {
                // Each has the keys that it was given.
                *history = HistoryAccess::Full;
            }
        }
        let members = engine.members(space).unwrap_or_default();
        let by_handle = |member: MemberEntry| Some((engine.member(space, &member.handle)?, member));
        let mut members: BTreeMap<UserId, MemberEntry> = members.into_iter().filter_map(by_handle).collect();
        for member in members.values_mut() {
            member.handle.clear();
        }
        let mut waiting = engine.waiting(space).unwrap_or_default();
        for member in &mut waiting {
            member.continued_here = false;
            member.identity_changed = false;
        }
        let mut banned = engine.banned(space).unwrap_or_default();
        for account in &mut banned {
            // The ban does not say how they went by.
            account.display_name = None;
        }
        Some(Self {
            view,
            members,
            applications: engine.applications(space).unwrap_or_default(),
            waiting,
            banned,
        })
    }
}

#[test]
#[ignore = "takes minutes, and what happens is never the same"]
fn every_phone_shows_what_is_so_on_the_real_servers() {
    let number = |name: &str| std::env::var(name).ok().and_then(|value| value.parse().ok());
    let seed = number("USIR_RANDOM_SEED").unwrap_or_else(|| {
        let mut seed = [0; 8];
        getrandom::fill(&mut seed).expect("random bytes");
        u64::from_le_bytes(seed)
    });
    println!("USIR_RANDOM_SEED={seed}");
    usir_testkit::block_on(async {
        let mut run = Run::new(seed).await;
        for _ in 0..number("USIR_RANDOM_OPS").unwrap_or(60) {
            run.step().await;
        }
        println!("everybody gets to everything");
        run.check().await;
    });
}
