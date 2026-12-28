// SPDX-License-Identifier: AGPL-3.0-only

//! The people whose messages this device has: the archive keeps how each of
//! them shows in the community, so that their messages have a name also when
//! they are out of it, and where nobody can read the community, as on a phone
//! that is not logged in. For the owner and the admins it keeps those who are
//! banned as well, who otherwise had no name on the list of them once the app
//! starts anew: a ban does not say whom it is about but by the account.

use super::*;

/// The archive has a record for each of them, in the module of the engine
/// ([`ARCHIVE_MODULE`]): keyed with this, the room ID of the space, `/` and
/// the account. A backup or a new phone takes them along, like the messages.
pub(super) const PERSON_PREFIX: &str = "person/";

/// The most characters of a name that are kept. The app gives nobody one of
/// more than [`events::MAX_NAME`].
const KEPT_NAME: usize = 256;

/// The longest address of a picture that is kept, in bytes.
const KEPT_AVATAR: usize = 512;

/// How somebody shows in a community, or did when they were in it last. It
/// has neither a name nor a picture until this device learns them.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct Person {
    v: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    avatar: Option<String>,
}

impl Person {
    fn new(member: Option<&SpaceMember>) -> Self {
        let name = member.and_then(|member| member.display_name.as_ref());
        let avatar = member.and_then(|member| member.avatar.as_ref());
        Self {
            v: RECORD_VERSION,
            name: name.map(|name| name.chars().take(KEPT_NAME).collect()),
            avatar: avatar.filter(|avatar| avatar.len() <= KEPT_AVATAR).cloned(),
        }
    }

    fn is_known(&self) -> bool {
        self.name.is_some() || self.avatar.is_some()
    }
}

fn person_key(space: &RoomId, user: &UserId) -> String {
    format!("{PERSON_PREFIX}{space}/{user}")
}

/// Puts `value` into the archive for `user`, or takes them out of it.
fn set_person(space: &RoomId, user: &UserId, value: Option<Vec<u8>>) -> Mutation {
    Mutation::SetRecord {
        module: ARCHIVE_MODULE.to_owned(),
        key: person_key(space, user),
        value,
    }
}

/// What `archive` has of one of them.
pub(super) async fn read_person(archive: &dyn Archive, space: &RoomId, user: &UserId) -> Result<Option<Person>> {
    let person = archive.record(ARCHIVE_MODULE, &person_key(space, user)).await?;
    Ok(person.and_then(|bytes| from_record(&bytes)))
}

/// Puts the people that `archive` has into their `communities`.
pub(super) async fn read_people(archive: &dyn Archive, communities: &mut BTreeMap<RoomId, Followed>) -> Result<()> {
    for (key, bytes) in archive.records(ARCHIVE_MODULE, PERSON_PREFIX).await? {
        // The ID of a community's space has no `/`.
        let whom = key.strip_prefix(PERSON_PREFIX).and_then(|key| key.split_once('/'));
        let Some(((space, user), person)) = whom.zip(from_record::<Person>(&bytes)) else {
            continue;
        };
        if let Some(f) = communities.get_mut(&RoomId::new(space)) {
            f.people.insert(UserId::new(user), person);
        }
    }
    Ok(())
}

impl Followed {
    /// See [`Engine::sender`].
    pub(super) fn sender(&self, user: &UserId, handle: String) -> view::Sender {
        let mut sender = view::sender(&self.space, user, handle);
        let kept = self.people.get(user).filter(|person| person.is_known());
        if let Some(kept) = kept.filter(|_| sender.role.is_none()) {
            sender.display_name.clone_from(&kept.name);
            sender.avatar.clone_from(&kept.avatar);
        }
        sender
    }

    /// The accounts banned from the community, as [`view::banned`] has them.
    pub(super) fn banned(&self, me: &UserId) -> Vec<BannedAccount> {
        let mut banned = view::banned(&self.space, me);
        for account in banned.iter_mut().filter(|account| account.display_name.is_none()) {
            let kept = self.people.get(&account.user_id);
            account.display_name = kept.and_then(|person| person.name.clone());
        }
        banned
    }

    /// What the archive should have of `user`; `None` when it has that. What
    /// counts is how somebody showed while they were in the community.
    fn person(&self, user: &UserId) -> Option<Person> {
        let kept = self.people.get(user);
        let member = self.space.members.get(user);
        let is_in = member.is_some_and(|member| member.membership == Membership::Join);
        if !is_in && kept.is_some_and(Person::is_known) {
            return None;
        }
        let person = Person::new(member);
        (kept != Some(&person)).then_some(person)
    }

    /// Whether the archive is to have `user`, for their messages or for the
    /// list of the banned, which only the owner and the admins have.
    fn keeps(&self, me: &UserId, user: &UserId) -> bool {
        let member = self.space.members.get(user);
        let banned = member.is_some_and(|member| member.membership == Membership::Ban && member.display_name.is_some());
        self.people.contains_key(user) || banned && self.space.role_of(me).is_admin()
    }

    /// Everybody of those that this device knows by now whom the archive is to
    /// have.
    pub(super) fn people_to_keep(&self, me: &UserId) -> BTreeSet<UserId> {
        let known = self.space.members.keys();
        known.filter(|user| self.keeps(me, user)).cloned().collect()
    }
}

impl Engine {
    /// Has the archive keep how `people` show in a community. Whoever stores
    /// messages of theirs calls this before: once it is through, the archive
    /// has them, also those whom this device does not know yet. From then on
    /// the engine keeps up with their names, and [`Self::sender`] gives the
    /// last one when they are out. It waits for no server. For a community
    /// that the engine does not follow yet, the archive gets them once it
    /// does.
    pub async fn keep_people(&self, space: &RoomId, people: &BTreeSet<UserId>) -> Result<()> {
        // One after the other, so that the last one written is the latest.
        let _turn = self.people_writes.lock().await;
        let changed: BTreeMap<UserId, Person> = {
            let mut inner = self.lock();
            let Inner { followed, early, .. } = &mut *inner;
            let Some(f) = followed.get(space) else {
                early.entry(space.clone()).or_default().extend(people.iter().cloned());
                return Ok(());
            };
            let people = people.iter().chain(early.get(space).into_iter().flatten());
            people
                .filter_map(|user| Some((user.clone(), f.person(user)?)))
                .collect()
        };
        if changed.is_empty() {
            return Ok(());
        }
        let records = changed
            .iter()
            .map(|(user, person)| Ok(set_person(space, user, Some(to_record(person)?))));
        let written = self.archive.commit(records.collect::<Result<_>>()?).await;
        let mut inner = self.lock();
        if written.is_err() {
            inner.unsaved.insert(space.clone());
        } else if let Some(f) = inner.followed.get_mut(space) {
            f.people.extend(changed);
            inner.early.remove(space);
        }
        written.map(|_| ())
    }

    /// Whether the archive is to have `user` of `space`.
    pub(super) fn is_kept(&self, space: &RoomId, user: &UserId) -> bool {
        let inner = self.lock();
        let followed = inner.followed.get(space);
        followed.is_some_and(|f| f.keeps(&self.me, user))
    }
}
