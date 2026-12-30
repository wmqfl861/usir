// SPDX-License-Identifier: AGPL-3.0-only

//! What the archive has of the communities: the engine begins with it, and a
//! phone on which nobody is logged in shows it ([`KeptCommunities`]).

use super::*;
use crate::roles::Role;

/// The archive module of the engine's records. Each community has one keyed
/// `space/` and the room ID of its space, with what the account knows of the
/// community, and, while there is something in it, one keyed `device/` and
/// the same ID, with what this device has at hand. A backup or a new phone
/// takes only the first along, and those keyed `person/`, of the people
/// whose messages the device has ([`Engine::keep_people`]) or who are banned.
pub const ARCHIVE_MODULE: &str = "community";

pub(super) const RECORD_PREFIX: &str = "space/";
pub(super) const DEVICE_RECORD_PREFIX: &str = "device/";
pub(super) const RECORD_VERSION: u32 = 1;

/// What the archive keeps of one community.
#[derive(Debug, Serialize, Deserialize)]
struct Record {
    v: u32,
    community: CommunityRef,
    /// Without the ordinary members, whom [`Engine::recall`] brings back.
    space: SpaceState,
    channels: BTreeMap<RoomId, ChannelState>,
    /// How the member's last application ended, as the community's server
    /// said.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    closed: Option<Closed>,
}

impl From<Record> for Followed {
    fn from(record: Record) -> Self {
        let mut followed = Self::new(record.community);
        followed.space = record.space;
        followed.channels = record.channels;
        followed.knows_channels = false;
        followed.closed = record.closed;
        followed
    }
}

/// What the archive keeps of what this device has at hand in a community.
/// It stays on the device: the phone that has it goes on with it, and a new
/// one with an older backup would invite people whose approval was taken
/// back since.
#[derive(Debug, Default, PartialEq, Serialize, Deserialize)]
struct DeviceRecord {
    v: u32,
    /// Invitations to the space and its channels not accepted yet: room to
    /// inviter. The server does not send them again after a restart.
    #[serde(default)]
    invitations: BTreeMap<RoomId, Option<UserId>>,
    /// See [`Followed::inviting`].
    #[serde(default)]
    inviting: BTreeMap<UserId, Invitee>,
    /// See [`Followed::knows_channels`].
    #[serde(default)]
    knows_channels: bool,
    /// See [`Followed::left`].
    #[serde(default)]
    left: bool,
    /// See [`Followed::waits`].
    #[serde(default)]
    waits: bool,
    /// See [`Followed::still_lost`].
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    lost: Vec<RoomId>,
    /// See [`Followed::profile`].
    #[serde(default, skip_serializing_if = "OwnProfile::is_empty")]
    profile: OwnProfile,
    /// See [`Followed::pictures`].
    #[serde(default, skip_serializing_if = "Pictures::is_empty")]
    pictures: Pictures,
}

impl DeviceRecord {
    /// The record as the archive keeps it: none when nothing is at hand.
    fn bytes(&self) -> Result<Option<Vec<u8>>> {
        let nobody = self.invitations.is_empty() && self.inviting.is_empty();
        let blank = self.profile.is_empty() && self.pictures.is_empty();
        let of_the_account = self.knows_channels || self.left || self.waits || !self.lost.is_empty();
        let nothing = nobody && blank && !of_the_account;
        (!nothing).then(|| to_record(self)).transpose()
    }
}

pub(super) fn to_record(record: &impl Serialize) -> Result<Vec<u8>> {
    serde_json::to_vec(record).map_err(|e| UsirError::internal(format!("community record: {e}")))
}

/// The record in `bytes`; `None` for one of another version, which is left
/// for that version.
pub(super) fn from_record<T: DeserializeOwned>(bytes: &[u8]) -> Option<T> {
    #[derive(Deserialize)]
    struct Version {
        v: u32,
    }
    let version = serde_json::from_slice::<Version>(bytes).ok()?;
    serde_json::from_slice(bytes)
        .ok()
        .filter(|_| version.v == RECORD_VERSION)
}

/// The space as the archive keeps it: the member, the owner, the admins and
/// the service account. The device itself has the others, and a community of
/// thousands is written often.
fn to_keep(space: &SpaceState, me: &UserId) -> SpaceState {
    let mut space = space.clone();
    let owner = space.settings.as_ref().map(|s| s.owner.clone());
    let admins = space.admins.clone();
    let service = space.service.clone();
    space.members.retain(|user, _| {
        user == me || Some(user) == owner.as_ref() || admins.contains(user) || Some(user) == service.as_ref()
    });
    space
}

/// The communities that `archive` has, by space, and the invitations that
/// this device has not accepted yet ([`Inner::invitations`]).
pub(super) async fn read_records(
    archive: &dyn Archive,
) -> Result<(BTreeMap<RoomId, Followed>, BTreeMap<RoomId, Option<UserId>>)> {
    let records = archive.records(ARCHIVE_MODULE, RECORD_PREFIX).await?;
    let at_hand = archive.records(ARCHIVE_MODULE, DEVICE_RECORD_PREFIX).await?;
    let mut communities = BTreeMap::<_, Followed>::new();
    for (_, bytes) in records {
        let Some(record) = from_record::<Record>(&bytes) else {
            continue;
        };
        communities.insert(record.community.space_id.clone(), record.into());
    }
    let mut invitations = BTreeMap::new();
    for (key, bytes) in at_hand {
        let space = key.strip_prefix(DEVICE_RECORD_PREFIX).map(RoomId::new);
        let Some(record) = from_record::<DeviceRecord>(&bytes) else {
            continue;
        };
        if let Some(followed) = space.and_then(|space| communities.get_mut(&space)) {
            followed.inviting = record.inviting;
            followed.knows_channels = record.knows_channels;
            followed.left = record.left;
            followed.waits = record.waits;
            followed.lost = record.lost.into_iter().collect();
            followed.profile = record.profile;
            followed.pictures = record.pictures;
            invitations.extend(record.invitations);
        }
    }
    read_people(archive, &mut communities).await?;
    Ok((communities, invitations))
}

impl Engine {
    pub(super) async fn persist(&self, space: &RoomId) -> Result<()> {
        let (record, at_hand, people) = {
            let inner = self.lock();
            let Some(f) = inner.followed.get(space) else {
                return Ok(());
            };
            let invitations = inner
                .invitations
                .iter()
                .filter(|(room, _)| *room == space || inner.channel_of.get(*room) == Some(space))
                .map(|(room, inviter)| (room.clone(), inviter.clone()))
                .collect();
            let record = Record {
                v: RECORD_VERSION,
                community: f.community.clone(),
                space: to_keep(&f.space, &self.me),
                channels: f.channels.clone(),
                closed: f.closed.clone(),
            };
            let own = f.space.membership_of(&self.me);
            let at_hand = DeviceRecord {
                v: RECORD_VERSION,
                invitations,
                inviting: f.inviting.clone(),
                knows_channels: f.knows_channels,
                left: f.left,
                waits: f.waits && matches!(own, Some(Membership::Invite | Membership::Knock)),
                lost: f.still_lost(&self.me),
                profile: f.profile.clone(),
                pictures: f.pictures.clone(),
            };
            let people = f.people_to_keep(&self.me);
            (to_record(&record)?, at_hand.bytes()?, people)
        };
        let records = vec![
            Self::set_record(RECORD_PREFIX, space, Some(record)),
            Self::set_record(DEVICE_RECORD_PREFIX, space, at_hand),
        ];
        let saved: Result<()> = async {
            self.archive.commit(records).await?;
            // Those whose messages this device has may show otherwise now, and
            // a name of somebody banned may be missing since the last try.
            self.keep_people(space, &people).await
        }
        .await;
        if saved.is_err() {
            self.lock().unsaved.insert(space.clone());
        }
        saved
    }

    pub(super) fn set_record(prefix: &str, space: &RoomId, value: Option<Vec<u8>>) -> Mutation {
        Mutation::SetRecord {
            module: ARCHIVE_MODULE.to_owned(),
            key: format!("{prefix}{space}"),
            value,
        }
    }
}

/// The communities of an account as its archive has them, for a phone that
/// is not logged in to it: as the phone last knew them, with nothing that the
/// user could do. Of the members the archive has only the owner, the admins
/// and the account itself, and besides them the people whose messages it has
/// ([`Self::sender`]). The handles tell people apart, and are good for
/// nothing else.
pub struct KeptCommunities {
    me: UserId,
    communities: BTreeMap<RoomId, Followed>,
    reports: Reports,
}

impl KeptCommunities {
    /// Reads those of the account `me`.
    pub async fn read(archive: &dyn Archive, me: UserId) -> Result<Self> {
        let (communities, _) = read_records(archive).await?;
        let reports = Reports::read(archive).await?;
        Ok(Self {
            me,
            communities,
            reports,
        })
    }

    /// The views of all of them, as [`Engine::communities`] gives them, with
    /// handles as in [`Self::members`].
    pub fn communities(&self, now: Timestamp) -> Vec<CommunityView> {
        self.communities.values().map(|f| self.show(f, now)).collect()
    }

    /// The view of one, as [`Engine::view`] gives it.
    pub fn view(&self, space: &RoomId, now: Timestamp) -> Option<CommunityView> {
        self.communities.get(space).map(|f| self.show(f, now))
    }

    /// Who sent a message in one of the channels, as [`Engine::sender`] gives
    /// it, with a handle as in [`Self::members`]. Besides the members that the
    /// archive has it knows those whose messages are there
    /// ([`Engine::keep_people`]).
    pub fn sender(&self, space: &RoomId, user: &UserId) -> Option<view::Sender> {
        let f = self.communities.get(space)?;
        Some(f.sender(user, view::opaque(user)))
    }

    /// The members of one that the archive has, as [`Engine::members`] gives
    /// them.
    pub fn members(&self, space: &RoomId, now: Timestamp) -> Option<Vec<MemberEntry>> {
        let f = self.communities.get(space)?;
        let mut members = view::members(&f.space, &self.me, &f.community.server_name, now, view::opaque);
        for member in &mut members {
            member.actions.clear();
        }
        Some(members)
    }

    /// The reports that the account sent in one, as [`Engine::sent_reports`]
    /// gives them.
    pub fn sent_reports(&self, space: &RoomId) -> Vec<SentReport> {
        let sent = |f| self.reports.sent_in(f, &self.me);
        self.communities.get(space).map_or_else(Vec::new, sent)
    }

    /// The reports that came in for the owner or an admin of one, as
    /// [`Engine::received_reports`] gives them.
    pub fn received_reports(&self, space: &RoomId) -> Vec<ReceivedReport> {
        let received = |f| self.reports.received_in(f, &self.me);
        self.communities.get(space).map_or_else(Vec::new, received)
    }

    fn show(&self, f: &Followed, now: Timestamp) -> CommunityView {
        let context = Context {
            now,
            server_reachable: true,
        };
        let mut view = f.view(&self.me, &context);
        view.actions.clear();
        if let Some(by) = &mut view.invited_by {
            by.handle = view::opaque(&by.user_id);
        }
        view
    }
}

/// One community as the archive has it, for whoever tells the user of one of
/// its messages while the app is not open. It reads no more than that takes:
/// the notification extension of iOS has little memory, and a community can
/// have thousands of people.
pub struct KeptCommunity(Followed);

impl KeptCommunity {
    /// Reads the one of `space`. `None` when the archive has no such
    /// community, or a newer version of the app wrote it.
    pub async fn read(archive: &dyn Archive, space: &RoomId) -> Result<Option<Self>> {
        let key = format!("{RECORD_PREFIX}{space}");
        let record = archive.record(ARCHIVE_MODULE, &key).await?;
        let record = record.and_then(|bytes| from_record::<Record>(&bytes));
        Ok(record.map(|record| Self(record.into())))
    }

    /// Whether the archive has the one of `space` at all, whichever version
    /// of the app wrote it.
    pub async fn is_there(archive: &dyn Archive, space: &RoomId) -> Result<bool> {
        let record = archive
            .record(ARCHIVE_MODULE, &format!("{RECORD_PREFIX}{space}"))
            .await?;
        Ok(record.is_some())
    }

    /// Its name.
    pub fn name(&self) -> Option<&str> {
        self.0.space.name.as_deref()
    }

    /// The name of its channel in `room`.
    pub fn channel_name(&self, room: &RoomId) -> Option<&str> {
        let key = self.0.space.status.as_ref()?.channel_key(room)?;
        let channel = self.0.space.channels.iter().find(|channel| channel.key == key)?;
        Some(&channel.name)
    }

    /// Whether its channels are known not to be encrypted
    /// ([`SpaceState::unencrypted`]).
    pub fn is_unencrypted(&self) -> bool {
        self.0.space.unencrypted()
    }

    /// The role of `user` in it. [`Role::Member`] also for somebody who is not
    /// in it, such as an admin who has left and is still on the list.
    pub fn role_of(&self, user: &UserId) -> Role {
        let member = view::sender(&self.0.space, user, String::new());
        member.role.unwrap_or(Role::Member)
    }

    /// The name of `user` in it, as [`KeptCommunities::sender`] gives it.
    /// `None` also for somebody whom this phone does not know.
    pub async fn name_of(&self, archive: &dyn Archive, user: &UserId) -> Result<Option<String>> {
        let member = view::sender(&self.0.space, user, String::new());
        if member.role.is_some() {
            return Ok(member.display_name);
        }
        let person = read_person(archive, &self.0.community.space_id, user).await?;
        Ok(person.and_then(|person| person.name))
    }
}
