// SPDX-License-Identifier: AGPL-3.0-only

//! Reports of a member or a message to the owner and the admins of a
//! community (C4 `contracts/events/report/`): from device to device,
//! end-to-end encrypted, so that no server learns of them.
//!
//! # Going out
//!
//! [`Engine::report`] keeps the report in the archive and sends it to
//! everyone whom it is for; [`Engine::tick`] sees to the rest. What could
//! not go out goes out as soon as it can. While nobody has confirmed that
//! they have it, all of them get it again after an hour, after six and then
//! every day, because one who changed phones in between never saw the copy
//! for the old one. A week after it was sent this ends: a report that nobody
//! confirmed is [`SentReportState::Unanswered`] then. Nothing goes out to
//! those who ran a community that is dissolved.
//!
//! Before every sending the engine checks who the recipient is, as before an
//! invitation into an encrypted community ([`Engine::checked_key`]), also in
//! an open one, and compares the master key with the one that the last
//! report to them went out for. A server that puts itself in the place of an
//! admin would read the report otherwise. Somebody it is not sure of does not
//! get it ([`ReportDelivery::HeldBack`]), the others do.
//!
//! An `org.usir.report.ack` counts when it comes from an account that the
//! report went out to, by a device that the master key it was sent for
//! vouches for.
//!
//! # Coming in
//!
//! A report is kept before the engine knows whether to take it, because a
//! sync brings it only once, and shows only when that is settled, in
//! [`Engine::tick`]:
//!
//! - it is about a community in which this account is the owner or an admin;
//! - who reports is a member of it, or was one until a week ago;
//! - the device that brought it is signed by the identity of that account,
//!   after a check of who that is. The gateway names the account as the
//!   servers do, and they can make up a device of it;
//! - the message that it names was sent by the account that it names, as far
//!   as this device can tell. A report says nothing of what the message
//!   says, and when neither this device nor the server has it (any more),
//!   only the reporter vouches for the rest ([`ReceivedReport::unconfirmed`]).
//!
//! The rest goes without an answer. What it takes the engine confirms to
//! every device of the reporter, each copy anew: the last confirmation may
//! not have come through.
//!
//! The reports of a community go once this account is neither its owner nor
//! an admin any more.
//!
//! # Without the network
//!
//! Who runs a community and who is in it may have changed while the app was
//! off. After a start both kinds wait until the engine has read the
//! community again: for one that goes out from the server, which it asks
//! each minute until it has answered.

use futures::StreamExt;
use futures::stream;
use usir_types::clock::timeout;
use usir_types::matrix::{DeviceInfo, DeviceTarget, EventEncryption};
use usir_types::{ConversationId, DeviceKey, MessageId, ReportReason};

use super::manage::Permission;
use super::*;
use crate::codes::{IDENTITY_UPDATING, REPORT_NO_RECIPIENT, TOO_MANY_REPORTS};
use crate::events::{Report, ReportedMessage};
use crate::roles::Role;

const HOUR: Duration = Duration::from_secs(60 * 60);
const DAY: Duration = Duration::from_secs(24 * 60 * 60);

/// How long this device sees to a report, and how long one that came in may
/// wait until it can be checked.
pub const REPORT_SEEN_TO_FOR: Duration = Duration::from_secs(7 * 24 * 60 * 60);

/// How long the lists keep a report: after it was sent, or dealt with.
const KEPT_FOR: Duration = Duration::from_secs(30 * 24 * 60 * 60);

/// How many new reports of one account in one community go out, or are taken,
/// within a day.
pub const REPORTS_PER_DAY: usize = 20;

/// How many reports may wait to be checked, and how many the list of one
/// community has. More than these are left to the other admins.
const MAX_WAITING: usize = 200;
const MAX_KEPT: usize = 1000;

/// The longest wait before the engine tries again what failed for a passing
/// reason, doubling from [`RETRY_AFTER`].
const MAX_RETRY: Duration = HOUR;

/// Whoever sends or checks something has this long, after which it counts as
/// cut off and is due again.
const LEASE: Duration = Duration::from_secs(10 * 60);

/// Accounts that the engine looks up and sends to at the same time.
const AT_ONCE: usize = 8;

/// How long somebody who reports something waits for the server to say who
/// runs the community. After that the report goes out later.
const ASKED_WITHIN: Duration = Duration::from_secs(5);

pub(super) const SENT_PREFIX: &str = "report/sent/";
pub(super) const RECEIVED_PREFIX: &str = "report/got/";

/// Whom or what a member reports to the owner and admins.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ReportTarget {
    /// A member as such, also one who has left since.
    Member(UserId),
    /// A message, and with it whoever sent it.
    Message(ReportedMessage),
}

/// A report that the account sent.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SentReport {
    /// What it says.
    pub report: Report,
    /// How far it is.
    pub state: SentReportState,
    /// Whom it is for, the owner first, and those it went out to while they
    /// were admins.
    pub recipients: Vec<(UserId, ReportDelivery)>,
}

/// How far a report is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SentReportState {
    /// Nobody has confirmed yet that they have it.
    Pending,
    /// Somebody has it.
    Arrived,
    /// Nobody confirmed it within a week. It goes out no more.
    Unanswered,
}

/// How far a report is on its way to one of those whom it is for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ReportDelivery {
    /// It has not gone out yet: there was no network, a server did not
    /// answer, or the account has no device that could read it.
    Waiting,
    /// It went out.
    Sent,
    /// The app of the account has it.
    Arrived,
    /// It does not go out, because this device cannot be sure who the
    /// account is: with one of [`crate::codes`]. After
    /// [`Engine::confirm_identity`] it does.
    HeldBack(UsirError),
}

/// A report that came in for the owner or an admin.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReceivedReport {
    /// For [`Engine::set_report_done`].
    pub id: String,
    /// Who reports.
    pub reporter: UserId,
    /// What it says.
    pub report: Report,
    /// Who is reported; `None` for a message for whose sender nobody
    /// vouches.
    pub reported: Option<UserId>,
    /// Neither this device nor the server has the message (any more): only
    /// the reporter says that it was there, and who sent it.
    pub unconfirmed: bool,
    /// When it came in.
    pub received: Timestamp,
    /// The user has dealt with it.
    pub done: bool,
}

/// The reports that this device keeps.
#[derive(Default)]
pub(super) struct Reports {
    /// Those that the account sent.
    sent: BTreeMap<SentKey, Outgoing>,
    /// Those that came in.
    received: BTreeMap<ReceivedKey, Incoming>,
    /// Those of which the archive could not take what changed, for the next
    /// call to write and to tell ([`Engine::finish`]).
    unsaved: BTreeSet<Key>,
}

/// The community and the ID of a report that the account sent.
type SentKey = (RoomId, String);

/// The community, the reporter and the ID of a report that came in: of each
/// there is one copy.
type ReceivedKey = (RoomId, UserId, String);

/// The key of a report's record.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Key {
    Sent(SentKey),
    Received(ReceivedKey),
}

impl Key {
    fn space(&self) -> &RoomId {
        match self {
            Self::Sent((space, _)) | Self::Received((space, _, _)) => space,
        }
    }

    fn record(&self) -> String {
        match self {
            Self::Sent((space, id)) => format!("{SENT_PREFIX}{space}/{id}"),
            Self::Received((space, reporter, id)) => format!("{RECEIVED_PREFIX}{space}/{reporter}/{id}"),
        }
    }
}

/// A report that the account sent, as the archive keeps it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct Outgoing {
    v: u32,
    report: Report,
    to: BTreeMap<UserId, Delivery>,
    /// How many of the times at which everyone gets it ([`round_at`]) are
    /// behind it.
    rounds: u32,
    /// The week is over.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    over: bool,
    /// The user took it off the list. It counts towards the limit of a day
    /// all the same.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    dismissed: bool,
}

/// How far a report is on its way to one account.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
struct Delivery {
    /// The last time it went out.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    went: Option<Went>,
    /// The app of the account has it.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    arrived: bool,
    /// Why it did not go out the last time, when this device could not be
    /// sure who the account is.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    held_back: Option<UsirError>,
    /// Tries in a row that failed for a passing reason.
    #[serde(skip)]
    failed: u32,
    /// It is not due before then. `None` after a start: at once.
    #[serde(skip)]
    next: Option<Timestamp>,
}

/// A report went out to an account.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct Went {
    at: Timestamp,
    /// The master key of the account whose devices it went to.
    master_key: MasterKey,
}

/// A report that came in, as the archive keeps it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct Incoming {
    v: u32,
    reporter: UserId,
    report: Report,
    received: Timestamp,
    /// The key of the device that brought the last copy, until this device
    /// has answered that.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    from: Option<DeviceKey>,
    /// `None` until this device knows that it takes it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    taken: Option<Taken>,
    /// See [`Delivery::failed`] and [`Delivery::next`], for the answer.
    #[serde(skip)]
    failed: u32,
    #[serde(skip)]
    next: Option<Timestamp>,
}

/// What a report that came in shows.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct Taken {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    reported: Option<UserId>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    unconfirmed: bool,
    /// When the user dealt with it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    done: Option<Timestamp>,
}

/// What this device finds of a message that a report names.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Found {
    /// It is there, and this account sent it.
    From(UserId),
    /// It is there, and nobody vouches for who sent it.
    Unvouched,
    /// Neither this device nor the server has it, or this device cannot read
    /// it.
    Nowhere,
}

/// What becomes of a copy of a report that came in.
enum Settled {
    /// This device confirmed it.
    Answered,
    /// It is not taken, or cannot be confirmed for good.
    Dropped,
    /// Not now.
    Later,
}

/// When everyone gets a report, that nobody has confirmed, for the time
/// `round`, counted from 0.
pub(super) fn round_at(sent: Timestamp, round: u32) -> Timestamp {
    let after = match round {
        0 => Duration::ZERO,
        1 => HOUR,
        2 => HOUR.saturating_mul(6),
        more => DAY.saturating_mul(more - 2),
    };
    sent.saturating_add(after)
}

/// How many of these times are not after `now`.
fn rounds_by(sent: Timestamp, now: Timestamp) -> u32 {
    let mut rounds = 0;
    while round_at(sent, rounds) <= now {
        rounds += 1;
    }
    rounds
}

/// How long to wait after `failed` failures in a row.
fn retry_after(failed: u32) -> Duration {
    let factor = 1u32.checked_shl(failed.saturating_sub(1)).unwrap_or(u32::MAX);
    RETRY_AFTER.saturating_mul(factor).min(MAX_RETRY)
}

/// Whether this device cannot be sure who an account is.
fn is_doubt(error: &UsirError) -> bool {
    use crate::codes::*;
    let codes = [
        IDENTITY_CHANGED,
        IDENTITY_NO_RECORD,
        IDENTITY_NOT_SET_UP,
        IDENTITY_UNPROVEN,
        IDENTITY_UPDATING,
        IDENTITY_WARNING,
    ];
    codes.contains(&error.code.as_str())
}

/// Whether trying again soon can help: a doubt stays until the user confirms
/// who the account is, or it sets up its identity. Only one that is just
/// renewing it is done in minutes.
fn passes(error: &UsirError) -> bool {
    !is_doubt(error) || error.code == IDENTITY_UPDATING
}

impl Outgoing {
    fn new(report: Report, to: Vec<UserId>, lease: Timestamp) -> Self {
        let delivery = Delivery {
            next: Some(lease),
            ..Delivery::default()
        };
        Self {
            v: RECORD_VERSION,
            to: to.into_iter().map(|user| (user, delivery.clone())).collect(),
            rounds: 1,
            report,
            over: false,
            dismissed: false,
        }
    }

    /// Those whom it names.
    fn people(&self) -> impl Iterator<Item = &UserId> {
        self.to.keys().chain(&self.report.user_id)
    }

    fn arrived(&self) -> bool {
        self.to.values().any(|delivery| delivery.arrived)
    }

    /// Whether it is to go out to somebody, now or later.
    fn goes_out(&self) -> bool {
        let owed = |delivery: &Delivery| delivery.is_owed();
        !self.dismissed && !self.over && (!self.arrived() || self.to.values().any(owed))
    }

    /// When the week is over.
    fn ends(&self) -> Timestamp {
        self.report.sent.saturating_add(REPORT_SEEN_TO_FOR)
    }

    /// When nothing of it is needed any more.
    fn goes(&self) -> Timestamp {
        let kept = if self.dismissed { DAY } else { KEPT_FOR };
        self.report.sent.saturating_add(kept)
    }

    /// When something is to do for it; `waits` while it cannot go out,
    /// because the server has not said who runs the community.
    fn deadline(&self, waits: bool) -> Timestamp {
        if self.dismissed || self.over {
            return self.goes();
        }
        if waits {
            return self.ends();
        }
        let round = (!self.arrived()).then(|| round_at(self.report.sent, self.rounds));
        let owed = self.to.values().filter(|delivery| delivery.is_owed());
        let owed = owed.map(|delivery| delivery.next.unwrap_or(Timestamp::UNIX_EPOCH));
        owed.chain(round).fold(self.ends(), Timestamp::min)
    }

    /// The report as the account `me` sees it, which sent it in the
    /// community of `f`.
    fn shown(&self, f: &Followed, me: &UserId) -> SentReport {
        let now = recipients(f, me, self.report.user_id.as_ref());
        let to = self
            .to
            .iter()
            .filter(|(user, to)| to.went.is_some() || now.contains(user));
        let mut recipients: Vec<_> = to.map(|(user, to)| (user.clone(), to.shown())).collect();
        // The rest stays by account.
        let owner = f.space.settings.as_ref().map(|settings| &settings.owner);
        recipients.sort_by_key(|(user, _)| Some(user) != owner);
        SentReport {
            report: self.report.clone(),
            state: match self.arrived() {
                true => SentReportState::Arrived,
                false if self.over => SentReportState::Unanswered,
                false => SentReportState::Pending,
            },
            recipients,
        }
    }
}

impl Delivery {
    /// Whether it goes out as soon as it can, whatever the others have
    /// answered.
    fn is_owed(&self) -> bool {
        !self.arrived && (self.went.is_none() || self.held_back.is_some())
    }

    fn shown(&self) -> ReportDelivery {
        match &self.held_back {
            _ if self.arrived => ReportDelivery::Arrived,
            Some(error) => ReportDelivery::HeldBack(error.clone()),
            None if self.went.is_some() => ReportDelivery::Sent,
            None => ReportDelivery::Waiting,
        }
    }
}

impl Incoming {
    /// Those whom it names.
    fn people(&self) -> impl Iterator<Item = &UserId> {
        let reported = self.taken.as_ref().and_then(|taken| taken.reported.as_ref());
        [Some(&self.reporter), reported].into_iter().flatten()
    }

    /// When something is to do for it.
    fn deadline(&self) -> Option<Timestamp> {
        let answer = self.from.as_ref().map(|_| self.next.unwrap_or(Timestamp::UNIX_EPOCH));
        let done = self.taken.as_ref().and_then(|taken| taken.done);
        answer
            .into_iter()
            .chain(done.map(|done| done.saturating_add(KEPT_FOR)))
            .min()
    }
}

/// Whether the account `user` runs the community of `f`.
fn runs(f: &Followed, user: &UserId) -> bool {
    f.space.membership_of(user) == Some(Membership::Join) && f.space.role_of(user) != Role::Member
}

/// Whom a report of `reported` in the community of `f` is for: the owner,
/// then the admins, without the account itself and whoever is reported. The
/// owner too can be reported. Nobody runs a community that is over.
fn recipients(f: &Followed, me: &UserId, reported: Option<&UserId>) -> Vec<UserId> {
    let space = &f.space;
    if space.dissolved.is_some() {
        return Vec::new();
    }
    let owner = space.settings.as_ref().map(|settings| &settings.owner);
    let admins = space.admins.iter().filter(|admin| Some(*admin) != owner);
    // Somebody of whom this device has not read whether they are in may be.
    let is_in = |user: &UserId| space.membership_of(user).is_none_or(|is| is == Membership::Join);
    let all = owner.into_iter().chain(admins);
    all.filter(|user| *user != me && Some(*user) != reported && Some(*user) != space.service.as_ref())
        .filter(|user| is_in(user))
        .cloned()
        .collect()
}

/// Whether the owner and the admins take a report of `user`: a member, or
/// somebody who was one until a week ago. A report that was under way when
/// they left still counts, and nobody writes to the admins for good.
fn may_report(space: &SpaceState, user: &UserId, now: Timestamp) -> bool {
    let Some(member) = space.members.get(user) else {
        return false;
    };
    let was_in = !matches!(member.previous, Some(Membership::Knock | Membership::Invite));
    let lately = member
        .since
        .is_none_or(|since| now < since.saturating_add(REPORT_SEEN_TO_FOR));
    match member.membership {
        Membership::Join => space.service.as_ref() != Some(user),
        Membership::Leave | Membership::Ban => was_in && lately,
        Membership::Knock | Membership::Invite => false,
    }
}

/// The devices of an account that `master_key` vouches for.
fn signed_devices(devices: &[DeviceInfo], master_key: &MasterKey) -> Vec<DeviceTarget> {
    let signed = devices
        .iter()
        .filter(|device| device.signed_by.as_ref() == Some(master_key));
    signed
        .map(|device| DeviceTarget {
            user_id: device.user_id.clone(),
            device_id: device.device_id.clone(),
        })
        .collect()
}

impl Reports {
    /// Those that the archive has.
    pub(super) async fn read(archive: &dyn Archive) -> Result<Self> {
        let sent = archive.records(ARCHIVE_MODULE, SENT_PREFIX).await?;
        let received = archive.records(ARCHIVE_MODULE, RECEIVED_PREFIX).await?;
        let sent = sent.iter().filter_map(|(_, bytes)| from_record::<Outgoing>(bytes));
        let sent = sent.map(|out| {
            let key = (out.report.community.space_id.clone(), out.report.report_id.clone());
            (key, out)
        });
        let received = received.iter().filter_map(|(_, bytes)| from_record::<Incoming>(bytes));
        let received = received.map(|report| {
            let space = report.report.community.space_id.clone();
            let key = (space, report.reporter.clone(), report.report.report_id.clone());
            (key, report)
        });
        Ok(Self {
            sent: sent.collect(),
            received: received.collect(),
            unsaved: BTreeSet::new(),
        })
    }

    /// See [`Engine::sent_reports`], for the community of `f`.
    pub(super) fn sent_in(&self, f: &Followed, me: &UserId) -> Vec<SentReport> {
        let space = &f.community.space_id;
        let sent = self.sent.iter();
        let sent = sent.filter(|((of, _), out)| of == space && !out.dismissed);
        let mut sent: Vec<SentReport> = sent.map(|(_, out)| out.shown(f, me)).collect();
        sent.sort_by(|a, b| (b.report.sent, &b.report.report_id).cmp(&(a.report.sent, &a.report.report_id)));
        sent
    }

    /// See [`Engine::received_reports`], for the community of `f`.
    pub(super) fn received_in(&self, f: &Followed, me: &UserId) -> Vec<ReceivedReport> {
        if !runs(f, me) {
            return Vec::new();
        }
        let space = &f.community.space_id;
        let received = self.received.iter().filter(|((of, _, _), _)| of == space);
        let mut received: Vec<ReceivedReport> = received
            .filter_map(|((_, reporter, id), report)| {
                let taken = report.taken.as_ref()?;
                Some(ReceivedReport {
                    id: format!("{reporter}/{id}"),
                    reporter: reporter.clone(),
                    report: report.report.clone(),
                    reported: taken.reported.clone(),
                    unconfirmed: taken.unconfirmed,
                    received: report.received,
                    done: taken.done.is_some(),
                })
            })
            .collect();
        received.sort_by(|a, b| (b.received, &b.id).cmp(&(a.received, &a.id)));
        received
    }

    /// Those whom one report names, once this device has checked it.
    fn named_in(&self, key: &Key) -> BTreeSet<UserId> {
        match key {
            Key::Sent(key) => {
                let sent = self.sent.get(key).into_iter();
                sent.flat_map(Outgoing::people).cloned().collect()
            }
            Key::Received(key) => {
                let received = self.received.get(key).filter(|report| report.taken.is_some());
                received.into_iter().flat_map(Incoming::people).cloned().collect()
            }
        }
    }

    /// The bytes of a record; `None` when there is none any more.
    fn bytes(&self, key: &Key) -> Result<Option<Vec<u8>>> {
        match key {
            Key::Sent(key) => self.sent.get(key).map(to_record).transpose(),
            Key::Received(key) => self.received.get(key).map(to_record).transpose(),
        }
    }

    /// The master key that a report went out to `user` for the last time.
    fn used_key(&self, user: &UserId) -> Option<MasterKey> {
        let went = self.sent.values().filter_map(|out| out.to.get(user)?.went.as_ref());
        went.max_by_key(|went| went.at).map(|went| went.master_key.clone())
    }

    /// Lets go of those in the community `space`.
    pub(super) fn forget(&mut self, space: &RoomId) {
        self.sent.retain(|(of, _), _| of != space);
        self.received.retain(|(of, _, _), _| of != space);
        self.unsaved.retain(|key| key.space() != space);
    }

    /// Whether the archive has them as they are now.
    pub(super) fn are_saved(&self) -> bool {
        self.unsaved.is_empty()
    }

    /// The user confirmed who `user` is: what they have not got yet is due.
    pub(super) fn confirmed(&mut self, user: &UserId, now: Timestamp) {
        for out in self.sent.values_mut() {
            if let Some(delivery) = out.to.get_mut(user).filter(|to| to.is_owed()) {
                delivery.next = Some(now);
            }
        }
    }
}

impl Inner {
    /// Whether a report in the community of `f` waits to go out until the
    /// server has said who runs it now: nobody else is to get it, not even
    /// somebody who did when the device last had a sync.
    pub(super) fn waits_for_server(&self, space: &RoomId, f: &Followed, me: &UserId) -> bool {
        let mut sent = self.reports.sent.iter().filter(|((of, _), _)| of == space);
        f.may_be_outdated(me) && sent.any(|(_, out)| out.goes_out())
    }

    /// When [`Engine::tick`] has something to do for a report.
    pub(super) fn reports_deadline(&self, me: &UserId) -> Option<Timestamp> {
        let sent = self.reports.sent.iter().filter_map(|((space, _), out)| {
            let f = self.followed.get(space)?;
            Some(out.deadline(f.may_be_outdated(me)))
        });
        let received = self.reports.received.iter().filter_map(|((space, _, _), report)| {
            let f = self.followed.get(space).filter(|f| !f.unread(me))?;
            if runs(f, me) {
                report.deadline()
            } else {
                Some(Timestamp::UNIX_EPOCH)
            }
        });
        sent.chain(received).min()
    }

    /// Lets go of the reports whose time is over, and of those that came in
    /// for somebody who does not run the community any more. Gives the
    /// records that changed.
    fn tidy_reports(&mut self, me: &UserId, now: Timestamp) -> Vec<Key> {
        let mut changed = Vec::new();
        self.reports.sent.retain(|key, out| {
            let ends = !out.over && out.ends() <= now;
            out.over |= ends;
            let goes = out.goes() <= now;
            if ends || goes {
                changed.push(Key::Sent(key.clone()));
            }
            !goes
        });
        let followed = &self.followed;
        self.reports.received.retain(|key, report| {
            let lost = followed.get(&key.0).is_some_and(|f| !runs(f, me));
            let done = report.taken.as_ref().and_then(|taken| taken.done);
            let goes = lost || done.is_some_and(|done| done.saturating_add(KEPT_FOR) <= now);
            if goes {
                changed.push(Key::Received(key.clone()));
            }
            !goes
        });
        changed
    }

    /// The reports that are due to go out, by account, and marks them as
    /// being sent.
    fn due_reports(&mut self, me: &UserId, now: Timestamp) -> BTreeMap<UserId, Vec<SentKey>> {
        let mut due: BTreeMap<UserId, Vec<SentKey>> = BTreeMap::new();
        for (key, out) in &mut self.reports.sent {
            let Some(f) = self.followed.get(&key.0) else {
                continue;
            };
            if f.may_be_outdated(me) || out.over || out.dismissed {
                continue;
            }
            let rounds = rounds_by(out.report.sent, now);
            let everyone = rounds > out.rounds && !out.arrived();
            out.rounds = out.rounds.max(rounds);
            let to = recipients(f, me, out.report.user_id.as_ref());
            // Whoever it went out to while they were an admin can confirm it.
            out.to
                .retain(|user, delivery| delivery.went.is_some() || to.contains(user));
            // It went out to somebody who is no longer one of those it is for:
            // this device does not send it to them again, so it no longer waits
            // to, which would leave something due for good. The record stays
            // only so that they can still confirm it.
            for (user, delivery) in &mut out.to {
                if !to.contains(user) && delivery.held_back.is_some() {
                    delivery.held_back = None;
                    delivery.next = None;
                    delivery.failed = 0;
                }
            }
            for user in to {
                let delivery = match everyone {
                    true => out.to.entry(user.clone()).or_default(),
                    false => {
                        let is_due = |to: &&mut Delivery| to.is_owed() && to.next.is_none_or(|next| next <= now);
                        let Some(delivery) = out.to.get_mut(&user).filter(is_due) else {
                            continue;
                        };
                        delivery
                    }
                };
                delivery.next = Some(now.saturating_add(LEASE));
                due.entry(user).or_default().push(key.clone());
            }
        }
        due
    }
}

impl Engine {
    /// Who gets a report of `target`: the owner, then the admins, without
    /// the user and whoever is reported. Empty when nobody is left.
    ///
    /// For the members, else `M_FORBIDDEN`. Fails with `NotFound` for a
    /// message that is not there, and with `InvalidInput` for the user and a
    /// message of theirs.
    pub async fn report_recipients(&self, space: &RoomId, target: &ReportTarget) -> Result<Vec<UserId>> {
        let (reported, _) = self.what_is_reported(space, target).await?;
        let inner = self.lock();
        let f = inner.followed.get(space).ok_or_else(not_followed)?;
        Ok(recipients(f, &self.me, reported.as_ref()))
    }

    /// Reports `target` to the owner and admins, with a comment of at most
    /// [`events::MAX_COMMENT`] characters. Returns once the report is in the
    /// archive and the engine tried to send it to each of them, with how far
    /// it got: also without a network, and when the server has not said since
    /// the start who runs the community and does not now, when the engine
    /// does not try yet. [`Engine::tick`] does the rest.
    /// Afterwards there is an [`Update::Reports`] to pass on.
    ///
    /// Fails, with nothing kept or sent, like [`Self::report_recipients`],
    /// with `InvalidInput` for a comment that is too long, with
    /// [`REPORT_NO_RECIPIENT`] when nobody would get it, and with
    /// [`TOO_MANY_REPORTS`] after [`REPORTS_PER_DAY`] reports in this
    /// community within a day.
    pub async fn report(
        &self,
        space: &RoomId,
        target: &ReportTarget,
        reason: ReportReason,
        comment: Option<&str>,
    ) -> Result<SentReport> {
        let comment = comment.map(str::trim).filter(|comment| !comment.is_empty());
        if comment.is_some_and(|comment| comment.chars().count() > events::MAX_COMMENT) {
            return Err(UsirError::invalid_input("the comment is too long"));
        }
        let (reported, message) = self.what_is_reported(space, target).await?;
        self.ask_who_runs(space).await;
        let now = self.clock.now();
        let id = MessageId::generate(now, self.rng.as_ref()).into_string();
        let key = (space.clone(), id.clone());
        let to = {
            let mut inner = self.lock();
            let f = inner.followed.get(space).ok_or_else(not_followed)?;
            let to = recipients(f, &self.me, reported.as_ref());
            if to.is_empty() {
                let nobody = "nobody but the reported member runs the community";
                return Err(UsirError::new(ErrorKind::Conflict, REPORT_NO_RECIPIENT, nobody));
            }
            let (community, waits) = (f.community.clone(), f.may_be_outdated(&self.me));
            let sent = inner.reports.sent.iter().filter(|((of, _), _)| of == space);
            let today = sent.map(|(_, out)| out.report.sent.saturating_add(DAY));
            let mut today: Vec<Timestamp> = today.filter(|counts_until| *counts_until > now).collect();
            if today.len() >= REPORTS_PER_DAY {
                today.sort_unstable();
                let wait = today[today.len() - REPORTS_PER_DAY].saturating_duration_since(now);
                let wait = u64::try_from(wait.as_millis()).unwrap_or(u64::MAX);
                let many = "the account sent as many reports in this community as it can in a day";
                return Err(UsirError::new(ErrorKind::RateLimited, TOO_MANY_REPORTS, many).with_retry_after_ms(wait));
            }
            let report = Report {
                report_id: id,
                community,
                message,
                user_id: reported,
                reason,
                comment: comment.map(ToOwned::to_owned),
                sent: now,
            };
            let mut out = Outgoing::new(report, to.clone(), now.saturating_add(LEASE));
            let to = if waits {
                // The first time, too, is for whoever runs it by then: the
                // server is asked once more.
                out.rounds = 0;
                Self::retry_later(&mut inner, now);
                Vec::new()
            } else {
                to
            };
            inner.reports.sent.insert(key.clone(), out);
            to
        };
        if let Err(error) = self.persist_reports([Key::Sent(key.clone())]).await {
            self.lock().reports.sent.remove(&key);
            return Err(error);
        }
        // From here on the report is there, whatever happens: a login that is
        // over shows with the next tick.
        let _ = self
            .send_reports(to.into_iter().map(|user| (user, vec![key.clone()])).collect())
            .await;
        let inner = self.lock();
        let f = inner.followed.get(space).ok_or_else(not_followed)?;
        let out = inner.reports.sent.get(&key).ok_or_else(no_report)?;
        Ok(out.shown(f, &self.me))
    }

    /// Reads the space from the server, if that was not done since the start
    /// and it answers in time.
    async fn ask_who_runs(&self, space: &RoomId) {
        let may_be_outdated = |f: &Followed| f.may_be_outdated(&self.me);
        if !self.lock().followed.get(space).is_some_and(may_be_outdated) {
            return;
        }
        let read = async {
            let _op = self.ops.lock().await;
            self.load_from_server(space).await
        };
        // Whoever reports something is waiting for this.
        if let Ok(Ok(())) = timeout(self.clock.as_ref(), ASKED_WITHIN, read).await {
            // The next call stores what is new, and tells of it.
            self.lock().unsaved.insert(space.clone());
        }
    }

    /// The reports that the account sent in one community, the latest first,
    /// for 30 days. Changes with an [`Update::Reports`], and whom one is for
    /// with an [`Update::Changed`] as well.
    pub fn sent_reports(&self, space: &RoomId) -> Vec<SentReport> {
        let inner = self.lock();
        let followed = inner.followed.get(space);
        followed.map_or_else(Vec::new, |f| inner.reports.sent_in(f, &self.me))
    }

    /// Takes a report off [`Self::sent_reports`]. This device sends it no
    /// more; who has it keeps it. Does nothing for one that is not there.
    pub async fn dismiss_report(&self, space: &RoomId, report_id: &str) -> Result<()> {
        let key = (space.clone(), report_id.to_owned());
        match self.lock().reports.sent.get_mut(&key) {
            Some(out) => out.dismissed = true,
            None => return Ok(()),
        }
        self.persist_reports([Key::Sent(key)]).await
    }

    /// The reports that came in for the owner or an admin of one community,
    /// the last one first; none for anybody else. One goes 30 days after it
    /// was dealt with. Changes with an [`Update::Reports`].
    pub fn received_reports(&self, space: &RoomId) -> Vec<ReceivedReport> {
        let inner = self.lock();
        let followed = inner.followed.get(space);
        followed.map_or_else(Vec::new, |f| inner.reports.received_in(f, &self.me))
    }

    /// Notes that the user has dealt with a report that came in, or has not
    /// after all; `id` is [`ReceivedReport::id`]. Fails with `NotFound` for
    /// one that is not there (any more).
    pub async fn set_report_done(&self, space: &RoomId, id: &str, done: bool) -> Result<()> {
        let (reporter, report_id) = id.rsplit_once('/').ok_or_else(no_report)?;
        let key = (space.clone(), UserId::new(reporter), report_id.to_owned());
        {
            let mut inner = self.lock();
            let report = inner.reports.received.get_mut(&key);
            let taken = report.and_then(|report| report.taken.as_mut()).ok_or_else(no_report)?;
            if taken.done.is_some() == done {
                return Ok(());
            }
            taken.done = done.then(|| self.clock.now());
        }
        self.persist_reports([Key::Received(key)]).await
    }

    /// Who `target` is, and the message, if it is one: for a member who
    /// reports it.
    async fn what_is_reported(
        &self,
        space: &RoomId,
        target: &ReportTarget,
    ) -> Result<(Option<UserId>, Option<ReportedMessage>)> {
        self.may(space, &Permission::Community(Action::Report))?;
        let (reported, message) = match target {
            ReportTarget::Member(user) => (Some(user.clone()), None),
            ReportTarget::Message(message) => match self.find_message(space, message).await? {
                Found::From(user) => (Some(user), Some(message.clone())),
                Found::Unvouched => (None, Some(message.clone())),
                Found::Nowhere => return Err(UsirError::not_found("no such message in the channel")),
            },
        };
        if reported.as_ref() == Some(&self.me) {
            return Err(UsirError::invalid_input("nobody reports themselves"));
        }
        Ok((reported, message))
    }

    /// Looks for a message of the community `space`: on this device, then on
    /// the server.
    async fn find_message(&self, space: &RoomId, message: &ReportedMessage) -> Result<Found> {
        let (room, encrypted) = {
            let inner = self.lock();
            let f = inner.followed.get(space).ok_or_else(not_followed)?;
            let rooms = f.space.status.as_ref().map(|status| &status.channels);
            let Some(room) = rooms.and_then(|rooms| rooms.get(&message.channel_key)) else {
                return Ok(Found::Nowhere);
            };
            (room.clone(), f.space.encrypted())
        };
        let conversation = ConversationId::of_channel(&room);
        let kept = self.archive.message_of_event(&conversation, &message.event_id).await?;
        // For the sender of one from an old backup nobody vouches: the server
        // may have the message itself.
        if let Some(kept) = kept.filter(|kept| !kept.is_from_old_backup()) {
            let marks = kept.marks();
            return Ok(match (marks.unreadable, marks.doubt) {
                (Some(_), _) => Found::Nowhere,
                (None, Some(_)) => Found::Unvouched,
                (None, None) => Found::From(kept.sender),
            });
        }
        let event = match self.matrix.event(&room, &message.event_id).await {
            Ok(event) => event,
            Err(e) if e.kind == ErrorKind::NotFound => return Ok(Found::Nowhere),
            Err(e) => return Err(e),
        };
        Ok(match event.encryption {
            _ if event.state_key.is_some() => Found::Nowhere,
            EventEncryption::UnableToDecrypt => Found::Nowhere,
            EventEncryption::Plain if !encrypted => Found::From(event.sender),
            EventEncryption::Decrypted {
                sender_master_key: Some(_),
                ..
            } => Found::From(event.sender),
            EventEncryption::Plain | EventEncryption::Decrypted { .. } => Found::Unvouched,
        })
    }

    // -- what goes out --------------------------------------------------------

    /// Sends the reports of `due` to these accounts, and notes how far each
    /// got. Fails when the login is over or the archive does.
    async fn send_reports(&self, due: BTreeMap<UserId, Vec<SentKey>>) -> Result<()> {
        let keys: BTreeSet<Key> = due.values().flatten().cloned().map(Key::Sent).collect();
        let sent = stream::iter(due).map(|(user, keys)| async move { self.send_reports_to(&user, &keys).await });
        let ended: Vec<Result<()>> = sent.buffer_unordered(AT_ONCE).collect().await;
        self.persist_reports(keys).await?;
        ended.into_iter().collect()
    }

    /// Sends the reports `keys` to `user`. Fails only when the login is over.
    async fn send_reports_to(&self, user: &UserId, keys: &[SentKey]) -> Result<()> {
        let used = self.lock().reports.used_key(user);
        let reachable: Result<_> = async {
            let master_key = self.checked_key(user, used.as_ref()).await?;
            let devices = self.matrix.devices(user).await?;
            Ok((signed_devices(&devices, &master_key), master_key))
        }
        .await;
        let mut over = Ok(());
        for key in keys {
            let report = self.lock().reports.sent.get(key).map(|out| out.report.clone());
            let Some(report) = report else {
                continue;
            };
            let went = match &reachable {
                Ok((devices, master_key)) => {
                    let content = events::report_content(&report);
                    let sent = self.send_to_devices(events::REPORT, devices, master_key, content).await;
                    sent.map(|()| master_key.clone())
                }
                Err(error) => Err(error.clone()),
            };
            if let Err(error) = &went
                && error.is_login_over()
            {
                over = Err(error.clone());
            }
            self.note_sending(key, user, went);
        }
        over
    }

    /// Sends a to-device message to `devices`, which `master_key` vouches
    /// for. Fails when it reached none of them.
    async fn send_to_devices(
        &self,
        event_type: &str,
        devices: &[DeviceTarget],
        master_key: &MasterKey,
        content: Value,
    ) -> Result<()> {
        let unreached = || {
            UsirError::new(
                ErrorKind::Unavailable,
                codes::NOT_FOUND,
                "no device of the account took it",
            )
        };
        if devices.is_empty() {
            return Err(unreached());
        }
        let sent = self
            .matrix
            .send_to_device(event_type, devices, master_key, content)
            .await?;
        let failed: BTreeSet<_> = sent.failed.iter().map(|target| &target.device_id).collect();
        if failed.len() >= devices.len() {
            return Err(unreached());
        }
        Ok(())
    }

    /// Notes how the sending of a report to `user` ended.
    fn note_sending(&self, key: &SentKey, user: &UserId, went: Result<MasterKey>) {
        let now = self.clock.now();
        let mut inner = self.lock();
        let Some(out) = inner.reports.sent.get_mut(key) else {
            return;
        };
        let sent = out.report.sent;
        let Some(delivery) = out.to.get_mut(user) else {
            return;
        };
        // The user confirmed who they are in the meantime.
        let confirmed = delivery.next.is_some_and(|next| next <= now);
        let error = match went {
            Ok(master_key) => {
                *delivery = Delivery {
                    went: Some(Went { at: now, master_key }),
                    arrived: delivery.arrived,
                    ..Delivery::default()
                };
                return;
            }
            Err(error) => error,
        };
        let soon = passes(&error);
        delivery.failed = if soon { delivery.failed.saturating_add(1) } else { 0 };
        let next = match soon {
            true => now.saturating_add(retry_after(delivery.failed)),
            false if confirmed => now,
            false => round_at(sent, rounds_by(sent, now)),
        };
        delivery.next = Some(next);
        delivery.held_back = is_doubt(&error).then_some(error);
    }

    /// Takes in that the app of `event.sender` has a report. Whether that is
    /// news.
    pub(super) async fn on_report_ack(&self, event: &ToDeviceEvent) -> Result<Vec<Update>> {
        let Some(id) = events::parse_report_ack(&event.content) else {
            return Ok(Vec::new());
        };
        let key = {
            let mut inner = self.lock();
            let mut sent = inner.reports.sent.iter_mut();
            let Some((key, out)) = sent.find(|((_, report_id), _)| *report_id == id) else {
                return Ok(Vec::new());
            };
            // A device that nobody signed, or another identity than the one
            // the report went to, proves nothing. This device looked up who
            // they are when it sent the report, so it knows by now.
            let counts = |to: &&mut Delivery| {
                let went = to.went.as_ref().map(|went| &went.master_key);
                !to.arrived && went.is_some() && went == event.sender_master_key.as_ref()
            };
            let Some(delivery) = out.to.get_mut(&event.sender).filter(counts) else {
                return Ok(Vec::new());
            };
            delivery.arrived = true;
            key.clone()
        };
        let space = key.0.clone();
        self.persist_reports([Key::Sent(key)]).await?;
        Ok(vec![Update::Reports(space)])
    }

    // -- what comes in --------------------------------------------------------

    /// Keeps a report that a sync brought until [`Engine::tick`] knows
    /// whether to take it.
    pub(super) async fn on_report(&self, event: &ToDeviceEvent) -> Result<()> {
        let (Some(report), Some(from)) = (events::parse_report(&event.content), event.sender_key.clone()) else {
            return Ok(());
        };
        let reporter = &event.sender;
        let space = report.community.space_id.clone();
        let key = (space.clone(), reporter.clone(), report.report_id.clone());
        let unread = {
            let inner = self.lock();
            let Some(f) = inner.followed.get(&space) else {
                return Ok(());
            };
            // The one who is reported gets none from an app of ours.
            let concerns_me = [Some(reporter), report.user_id.as_ref()].contains(&Some(&self.me));
            if f.community != report.community || !runs(f, &self.me) || concerns_me {
                return Ok(());
            }
            f.unread(&self.me)
        };
        if !unread {
            // Without an answer the tick asks again.
            let takes = self.takes_from(&space, reporter, self.clock.now());
            if let Ok(Ok(false)) = timeout(self.clock.as_ref(), MEMBERS_WITHIN, takes).await {
                return Ok(());
            }
        }
        {
            let mut inner = self.lock();
            let received = &mut inner.reports.received;
            if let Some(known) = received.get_mut(&key) {
                (known.from, known.failed, known.next) = (Some(from), 0, None);
            } else {
                let waiting = || received.iter().filter(|(_, report)| report.taken.is_none());
                let theirs = waiting().filter(|((_, by, _), _)| by == reporter).count();
                let here = received.keys().filter(|(of, _, _)| *of == space).count();
                if theirs >= REPORTS_PER_DAY || waiting().count() >= MAX_WAITING || here >= MAX_KEPT {
                    return Ok(());
                }
                let incoming = Incoming {
                    v: RECORD_VERSION,
                    reporter: reporter.clone(),
                    report,
                    received: self.clock.now(),
                    from: Some(from),
                    taken: None,
                    failed: 0,
                    next: None,
                };
                received.insert(key.clone(), incoming);
            }
        }
        self.persist_reports([Key::Received(key)]).await
    }

    /// Checks the reports `keys` that `reporter` sent, takes those it can
    /// and confirms them. The communities that have a new one go into
    /// `taken`. Fails when the login is over or the archive does.
    async fn check_reports_of(&self, reporter: &UserId, keys: &[ReceivedKey], taken: &mut Vec<RoomId>) -> Result<()> {
        let who: Result<_> = async {
            // Nothing for the user to confirm: the reporter's app sends it
            // again, and by then they may know them.
            let (master_key, _) = self.who_is(reporter, None).await?;
            let master_key = master_key?;
            let devices = self.matrix.devices(reporter).await?;
            Ok((devices, master_key))
        }
        .await;
        for key in keys {
            let settled = match &who {
                Ok((devices, master_key)) => self.check_report(key, devices, master_key, taken).await,
                Err(error) => Err(error.clone()),
            };
            let (settled, over) = match settled {
                Ok(settled) => (settled, None),
                Err(error) if passes(&error) => (Settled::Later, error.is_login_over().then_some(error)),
                Err(_) => (Settled::Dropped, None),
            };
            self.note_check(key, &settled);
            self.persist_reports([Key::Received(key.clone())]).await?;
            if let Some(error) = over {
                return Err(error);
            }
        }
        Ok(())
    }

    /// Checks one report, whose reporter has `devices`, of which those that
    /// `master_key` signed are theirs. A report that is taken goes into the
    /// archive before anybody hears that this device has it.
    async fn check_report(
        &self,
        key: &ReceivedKey,
        devices: &[DeviceInfo],
        master_key: &MasterKey,
        taken: &mut Vec<RoomId>,
    ) -> Result<Settled> {
        let known = self.lock().reports.received.get(key).cloned();
        let Some(known) = known else {
            return Ok(Settled::Dropped);
        };
        let brought = |device: &DeviceInfo| known.from.is_some() && device.key == known.from;
        let signed = |device: &DeviceInfo| device.signed_by.as_ref() == Some(master_key);
        if !devices.iter().any(|device| brought(device) && signed(device)) {
            return Ok(Settled::Dropped);
        }
        let mut kept = true;
        if known.taken.is_none() {
            let Some(shows) = self.judge(key, &known).await? else {
                return Ok(Settled::Dropped);
            };
            kept = self.take(key, shows);
            if kept {
                taken.push(key.0.clone());
                self.persist_reports([Key::Received(key.clone())]).await?;
            }
        }
        let content = events::report_ack_content(&key.2);
        let targets = signed_devices(devices, master_key);
        self.send_to_devices(events::REPORT_ACK, &targets, master_key, content)
            .await?;
        Ok(if kept { Settled::Answered } else { Settled::Dropped })
    }

    /// What a report shows if this device takes it; `None` if it does not.
    async fn judge(&self, key: &ReceivedKey, incoming: &Incoming) -> Result<Option<Taken>> {
        let (space, reporter, _) = key;
        let runs_it = self.lock().followed.get(space).is_some_and(|f| runs(f, &self.me));
        if !runs_it || !self.takes_from(space, reporter, incoming.received).await? {
            return Ok(None);
        }
        let named = incoming.report.user_id.clone();
        let shows = |reported, unconfirmed| {
            Some(Taken {
                reported,
                unconfirmed,
                done: None,
            })
        };
        let Some(message) = &incoming.report.message else {
            return Ok(shows(named, false));
        };
        Ok(match self.find_message(space, message).await? {
            Found::From(sender) if named.as_ref().is_some_and(|named| *named != sender) => None,
            Found::From(sender) => shows(Some(sender), false),
            Found::Unvouched => shows(None, false),
            Found::Nowhere => shows(named, true),
        })
    }

    /// Whether the owner and the admins of `space` take a report of `user`
    /// from the time `at` ([`may_report`]). Somebody whom this device does not
    /// know there may be one of those that it does not have yet.
    async fn takes_from(&self, space: &RoomId, user: &UserId, at: Timestamp) -> Result<bool> {
        let known = {
            let inner = self.lock();
            let followed = inner.followed.get(space).map(|f| &f.space);
            let followed = followed.filter(|space| space.members.contains_key(user));
            followed.map(|space| may_report(space, user, at))
        };
        match known {
            Some(takes) => Ok(takes),
            None => Ok(self.find_membership(space, user).await? == Some(Membership::Join)),
        }
    }

    /// Puts a report into the list, unless its reporter has as many there as
    /// they can send in a day.
    fn take(&self, key: &ReceivedKey, shows: Taken) -> bool {
        let (space, reporter, _) = key;
        let since = self.clock.now().saturating_sub(DAY);
        let mut inner = self.lock();
        let received = &mut inner.reports.received;
        let theirs = received.iter().filter(|((of, by, _), _)| of == space && by == reporter);
        let today = theirs.filter(|(_, report)| report.taken.is_some() && report.received > since);
        if today.count() >= REPORTS_PER_DAY {
            return false;
        }
        if let Some(report) = received.get_mut(key) {
            report.taken = Some(shows);
        }
        true
    }

    /// Notes what became of a copy of a report.
    fn note_check(&self, key: &ReceivedKey, settled: &Settled) {
        let now = self.clock.now();
        let mut inner = self.lock();
        let received = &mut inner.reports.received;
        let Some(report) = received.get_mut(key) else {
            return;
        };
        let too_late = report.received.saturating_add(REPORT_SEEN_TO_FOR) <= now;
        match settled {
            Settled::Later if !too_late => {
                report.failed = report.failed.saturating_add(1);
                report.next = Some(now.saturating_add(retry_after(report.failed)));
            }
            _ if report.taken.is_some() => report.from = None,
            _ => {
                received.remove(key);
            }
        }
    }

    // -- both -----------------------------------------------------------------

    /// Does what is due for the reports: see the module. What changed goes
    /// into `updates`, also when something fails.
    pub(super) async fn see_to_reports(&self, now: Timestamp, updates: &mut Vec<Update>) -> Result<()> {
        let (tidied, due, came_in) = {
            let mut inner = self.lock();
            let inner = &mut *inner;
            let tidied = inner.tidy_reports(&self.me, now);
            let due = inner.due_reports(&self.me, now);
            let mut came_in: BTreeMap<UserId, Vec<ReceivedKey>> = BTreeMap::new();
            for (key, report) in &mut inner.reports.received {
                let read = inner.followed.get(&key.0).is_some_and(|f| !f.unread(&self.me));
                if read && report.from.is_some() && report.next.is_none_or(|next| next <= now) {
                    report.next = Some(now.saturating_add(LEASE));
                    came_in.entry(key.1.clone()).or_default().push(key.clone());
                }
            }
            (tidied, due, came_in)
        };
        let mut changed: BTreeSet<RoomId> = tidied.iter().map(|key| key.space().clone()).collect();
        changed.extend(due.values().flatten().map(|(space, _)| space.clone()));
        let mut done = self.persist_reports(tidied).await;
        let checks = stream::iter(came_in).map(|(reporter, keys)| async move {
            let mut taken = Vec::new();
            let checked = self.check_reports_of(&reporter, &keys, &mut taken).await;
            (checked, taken)
        });
        let checks = checks.buffer_unordered(AT_ONCE).collect::<Vec<_>>();
        let (checks, sent) = futures::join!(checks, self.send_reports(due));
        for (checked, taken) in checks {
            changed.extend(taken);
            done = done.and(checked);
        }
        updates.extend(changed.into_iter().map(Update::Reports));
        done.and(sent)
    }

    /// Reads the reports back from the archive.
    pub(super) async fn read_reports(&self) -> Result<()> {
        let reports = Reports::read(&*self.archive).await?;
        self.lock().reports = reports;
        Ok(())
    }

    /// Writes these reports into the archive as they are now, or takes them
    /// out when they are gone.
    async fn persist_reports(&self, keys: impl IntoIterator<Item = Key>) -> Result<()> {
        let keys: Vec<Key> = keys.into_iter().collect();
        let written = self.write_reports(&keys).await;
        if written.is_err() {
            self.lock().reports.unsaved.extend(keys);
        }
        written
    }

    /// Writes what the archive did not take before, and tells of it.
    pub(super) async fn write_unsaved_reports(&self, untold: &mut Vec<Update>) -> Result<()> {
        let unsaved = std::mem::take(&mut self.lock().reports.unsaved);
        untold.extend(unsaved.iter().map(|key| Update::Reports(key.space().clone())));
        self.persist_reports(unsaved).await
    }

    /// See [`Self::persist_reports`]. Those whom a report names keep their
    /// names in the archive: they may be out of the community before anybody
    /// looks into it.
    async fn write_reports(&self, keys: &[Key]) -> Result<()> {
        if keys.is_empty() {
            return Ok(());
        }
        for key in keys {
            let people = self.lock().reports.named_in(key);
            self.keep_people(key.space(), &people).await?;
        }
        // One after the other, so that the last one written is the latest.
        let _turn = self.report_writes.lock().await;
        let mutations: Vec<Mutation> = {
            let inner = self.lock();
            let records = keys.iter().map(|key| {
                Ok(Mutation::SetRecord {
                    module: ARCHIVE_MODULE.to_owned(),
                    key: key.record(),
                    value: inner.reports.bytes(key)?,
                })
            });
            records.collect::<Result<_>>()?
        };
        self.archive.commit(mutations).await?;
        Ok(())
    }
}

fn no_report() -> UsirError {
    UsirError::not_found("no such report")
}
