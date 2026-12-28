// SPDX-License-Identifier: AGPL-3.0-only

//! The files of a [`FakeMatrix`]: kept as Synapse keeps them, and declared
//! as the U社 server modules have it (`usir_synapse/media/`). The latter is
//! for `crate::server_api`.
//!
//! The server is set to take no file that nobody declared. What nobody
//! confirmed in time is gone at once, where the real one comes round to it
//! later. Not simulated: how much of a community one member may fill, and
//! what else ends a file but the message that shows it.

use std::collections::{BTreeMap, VecDeque};
use std::sync::Arc;
use std::time::Duration;

use futures::{StreamExt, TryStreamExt, stream};
use serde_json::{Value, json};
use usir_types::error::codes::{M_LIMIT_EXCEEDED, M_UNKNOWN};
use usir_types::error_codes::*;
use usir_types::media::{InCommunity, MediaClaim, MediaDeclaration, MediaDownload, MediaStream, MediaUri, MediaUse};
use usir_types::server_api::CommunityFile;
use usir_types::{CommunityRef, EventId, Result, RoomId, Timestamp, UserId, UsirError};

use super::communities::STATUS;
use super::{FakeMatrix, FakeMatrixClient, Server, forbidden, not_found};
use crate::server_api::{answer, invalid_param, refused};

/// How long an address waits for its file, and a declared file for the event
/// that shows it: the default of Synapse and of our modules.
pub const FILES_WAIT: Duration = Duration::from_secs(24 * 60 * 60);
/// The largest file that a server takes by default
/// (`media.max_file_bytes`).
pub const LARGEST_FILE: u64 = 100 << 20;

/// How many addresses of one account wait at a time on our servers.
const WAITING: usize = 20;

/// How much the files of an account, and those of a community, may take.
#[derive(Clone, Copy)]
pub(crate) struct FileLimits {
    pub(crate) account: u64,
    pub(crate) community: u64,
}

/// What a phone has asked its server about files, whether or not that got
/// there.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FileRequest {
    /// An address for one.
    Reserve,
    /// To know what will be at an address.
    Declare(MediaDeclaration),
    /// To take the one for this address.
    Upload(MediaUri),
    /// The one at this address.
    Download(MediaUri),
    /// To keep the one with this claim for as long as an event shows it.
    Confirm(String, Option<EventId>),
    /// To delete the one with this claim.
    Release(String),
}

#[derive(Default)]
pub(super) struct Files {
    addresses: BTreeMap<MediaUri, Address>,
    /// By their names, in the order in which the server lists them.
    claims: BTreeMap<String, Claim>,
    /// What somebody has asked for, in order.
    requests: Vec<FileRequest>,
    /// Test control: see [`FakeMatrix::stop_files_after`].
    stop_after: Option<usize>,
    /// Test control: see [`FakeMatrix::refuse_uploads`].
    refusals: VecDeque<UsirError>,
    /// Test control: see [`FakeMatrix::cut_off_uploads`].
    cuts_off: bool,
    /// What has come since then, without the server saying that it is there.
    unfinished: BTreeMap<MediaUri, File>,
    /// Test control: see [`FakeMatrix::fail_files`].
    fail: Option<UsirError>,
    /// Test control: see [`FakeMatrix::hide_file_sizes`].
    hides_sizes: bool,
    /// Test control: see [`FakeMatrix::set_files_wait`].
    wait: Option<Duration>,
}

/// What is at an address, and its media type.
type File = (Arc<[u8]>, String);

struct Address {
    /// `None` when it is one of another server.
    owner: Option<UserId>,
    reserved: Timestamp,
    file: Option<File>,
}

/// What an account said about a file of its own.
struct Claim {
    uri: MediaUri,
    user: UserId,
    used_for: MediaUse,
    /// The room of the event that shows it, if only one is right.
    room: Option<RoomId>,
    size: u64,
    declared: Timestamp,
    /// How long it waits for its confirmation.
    wait: Duration,
    confirmed: bool,
    /// The event that shows it, unless it is the picture of a global profile.
    event: Option<EventId>,
}

impl Address {
    fn waits(&self, now: Timestamp) -> bool {
        self.file.is_none() && now.saturating_duration_since(self.reserved) < FILES_WAIT
    }
}

impl Claim {
    /// How long it still counts unless it is confirmed.
    fn valid_for(&self, now: Timestamp) -> Duration {
        self.wait.saturating_sub(now.saturating_duration_since(self.declared))
    }

    fn is_over(&self, now: Timestamp) -> bool {
        !self.confirmed && self.valid_for(now).is_zero()
    }

    fn space(&self) -> Option<&RoomId> {
        match &self.used_for {
            MediaUse::Community(community, _) => Some(&community.space_id),
            MediaUse::DirectChat | MediaUse::Profile => None,
        }
    }

    fn says(&self, user: &UserId, declaration: &MediaDeclaration) -> bool {
        let said = (&declaration.used_for, declaration.size);
        self.user == *user && (&self.used_for, self.size) == said
    }
}

impl Files {
    /// The claims that count.
    fn claims(&self, now: Timestamp) -> impl Iterator<Item = (&String, &Claim)> {
        self.claims.iter().filter(move |(_, claim)| !claim.is_over(now))
    }

    fn claim_of(&self, uri: &MediaUri) -> Option<(&String, &Claim)> {
        self.claims.iter().find(|(_, claim)| claim.uri == *uri)
    }

    fn space_of(&self, now: Timestamp, whose: impl Fn(&Claim) -> bool) -> u64 {
        let claims = self.claims(now).filter(|(_, claim)| whose(claim));
        claims.map(|(_, claim)| claim.size).sum()
    }

    /// Whether the server gives out what is at `uri`.
    fn has(&self, uri: &MediaUri, now: Timestamp) -> bool {
        let is_over = self.claim_of(uri).is_some_and(|(_, claim)| claim.is_over(now));
        !is_over && self.addresses.get(uri).is_some_and(|address| address.file.is_some())
    }

    /// Ends a claim and deletes its file. An address without one goes on
    /// waiting.
    fn delete(&mut self, claim_id: &str) {
        if let Some(claim) = self.claims.remove(claim_id)
            && self
                .addresses
                .get(&claim.uri)
                .is_some_and(|address| address.file.is_some())
        {
            self.addresses.remove(&claim.uri);
        }
    }

    /// Deletes the files that `event` shows, as somebody deletes it.
    pub(super) fn delete_shown_by(&mut self, event: &EventId) {
        let shown = |(id, claim): (&String, &Claim)| (claim.event.as_ref() == Some(event)).then(|| id.clone());
        let ids: Vec<_> = self.claims.iter().filter_map(shown).collect();
        ids.iter().for_each(|id| self.delete(id));
    }
}

/// The addresses that an unencrypted message shows.
fn shown_in(content: &Value) -> [Option<&str>; 4] {
    let info = &content["info"];
    let addresses = [
        &content["url"],
        &content["file"]["url"],
        &info["thumbnail_url"],
        &info["thumbnail_file"]["url"],
    ];
    addresses.map(Value::as_str)
}

impl Server {
    fn reserve_file(&mut self, user: &UserId) -> Result<MediaUri> {
        let now = self.clock.now();
        let own = |address: &&Address| address.owner.as_ref() == Some(user) && address.waits(now);
        let waiting = self.files.addresses.values().filter(own);
        let since: Vec<_> = waiting.map(|address| address.reserved).collect();
        if let Some(first) = since.iter().min().filter(|_| since.len() >= WAITING) {
            let wait = FILES_WAIT - now.saturating_duration_since(*first);
            let params = json!({ "retry_after_ms": wait.as_millis() as u64 });
            return Err(answer(429, M_LIMIT_EXCEEDED, params));
        }
        let id = format!("fakeFile{:016}", self.next());
        let uri = MediaUri::parse(&format!("mxc://{}/{id}", self.name)).expect("the address of a file");
        let address = Address {
            owner: Some(user.clone()),
            reserved: now,
            file: None,
        };
        self.files.addresses.insert(uri.clone(), address);
        Ok(uri)
    }

    /// `user` has uploaded `file` to `uri`.
    fn take_file(&mut self, user: &UserId, uri: &MediaUri, media_type: &str, file: Vec<u8>) -> Result<()> {
        let now = self.clock.now();
        let declared = self.files.claim_of(uri).map(|(_, claim)| claim.size);
        let address = self.files.addresses.get_mut(uri);
        let address =
            address.filter(|address| address.owner.is_some() && (address.waits(now) || address.file.is_some()));
        let address = address.ok_or_else(|| not_found("no such address"))?;
        if address.owner.as_ref() != Some(user) {
            return Err(forbidden("the address of another account"));
        }
        if address.file.is_some() || self.files.unfinished.contains_key(uri) {
            return Err(answer(409, "M_CANNOT_OVERWRITE_MEDIA", json!({})));
        }
        match declared {
            None => return Err(answer(413, "M_TOO_LARGE", json!({}))),
            Some(size) if size != file.len() as u64 => return Err(answer(400, M_UNKNOWN, json!({}))),
            Some(_) => {}
        }
        let file = (file.into(), media_type.to_owned());
        if self.files.cuts_off {
            self.files.unfinished.insert(uri.clone(), file);
            return Err(UsirError::network("the way broke off"));
        }
        address.file = Some(file);
        Ok(())
    }

    fn give_file(&self, uri: &MediaUri) -> Result<Arc<[u8]>> {
        let now = self.clock.now();
        let address = self.files.addresses.get(uri);
        match address {
            Some(address) if address.waits(now) => Err(answer(504, "M_NOT_YET_UPLOADED", json!({}))),
            Some(Address {
                file: Some((file, _)), ..
            }) if self.files.has(uri, now) => Ok(file.clone()),
            _ => Err(not_found("no such file")),
        }
    }

    /// Whether `user` may send events of `event_type` in `room`: state events,
    /// or messages.
    fn may_send(&self, room: &RoomId, user: &UserId, event_type: &str, is_state: bool) -> bool {
        let (default, unset) = match is_state {
            true => ("state_default", 50),
            false => ("events_default", 0),
        };
        let levels = self.state_content(room, "m.room.power_levels", "");
        let level = levels.and_then(|levels| {
            let of_its_own = levels["events"][event_type].as_i64();
            of_its_own.or_else(|| levels[default].as_i64())
        });
        self.require_joined(room, user).is_ok() && self.power_level(room, user) >= level.unwrap_or(unset)
    }

    /// The room of the event that will show a file of `user`, if only one is
    /// right. Fails when the account may not put it there.
    fn room_for_file(&self, user: &UserId, used_for: &MediaUse) -> Result<Option<RoomId>> {
        let MediaUse::Community(community, place) = used_for else {
            return Ok(None);
        };
        let space = &community.space_id;
        let known = self.community(space).filter(|known| known.members.contains(user));
        let room = known.and_then(|known| match place {
            InCommunity::Picture => {
                let may = self.may_send(space, user, "m.room.avatar", true);
                may.then(|| space.clone())
            }
            InCommunity::MemberPicture => known.dissolves.is_none().then(|| space.clone()),
            InCommunity::Channel(key) => {
                let status = self.state_content(space, STATUS, "")?;
                let room = RoomId::new(status["channels"][key].as_str()?);
                let may = self.may_send(&room, user, "m.room.encrypted", false);
                may.then_some(room)
            }
        });
        room.map(Some).ok_or_else(|| refused(USIR_MEDIA_NOT_ALLOWED, json!({})))
    }

    /// Whether the event of that room shows the file of `claim`, or the
    /// global profile where that is its place.
    fn is_shown(&self, claim: &Claim, by: Option<(&RoomId, &EventId)>) -> bool {
        let uri = claim.uri.as_str();
        if claim.used_for == MediaUse::Profile {
            let account = self.accounts.get(&claim.user);
            return account.and_then(|account| account.avatar.as_deref()) == Some(uri);
        }
        let Some((room, event)) = by else {
            return false;
        };
        let found = self.rooms.get(room).and_then(|room| {
            let position = room.positions.get(event)?;
            room.timeline.get(*position)
        });
        // What a deleted one said is gone.
        let sent = found.filter(|event| event.sender == claim.user);
        let Some(event) = sent.filter(|_| claim.room.as_ref().is_none_or(|right| right == room)) else {
            return false;
        };
        let is_state = |event_type: &str, state_key: &str, field: &str| {
            let is_that = event.event_type == event_type && event.state_key.as_deref() == Some(state_key);
            is_that && event.content[field] == uri
        };
        match &claim.used_for {
            MediaUse::Community(_, InCommunity::Picture) => is_state("m.room.avatar", "", "url"),
            MediaUse::Community(_, InCommunity::MemberPicture) => {
                is_state("m.room.member", claim.user.as_str(), "avatar_url")
            }
            // Nobody but those with the key sees what is in the others.
            _ => event.megolm.is_some() || shown_in(&event.content).contains(&Some(uri)),
        }
    }
}

impl FakeMatrix {
    /// How many bytes of a file come at once: a number that nobody but a test
    /// may count on.
    pub const PIECE: usize = 10_007;

    /// Test control: the server gets `file` when somebody asks for `uri`, the
    /// address of a file on another one.
    pub fn put_file(&self, uri: &MediaUri, file: &[u8]) {
        let mut server = self.lock();
        let address = Address {
            owner: None,
            reserved: server.clock.now(),
            file: Some((file.into(), "application/octet-stream".to_owned())),
        };
        server.files.addresses.insert(uri.clone(), address);
    }

    /// Test control: the server has nothing at `uri` any more, as when it was
    /// kept for long enough.
    pub fn lose_file(&self, uri: &MediaUri) {
        self.lock().files.addresses.remove(uri);
    }

    /// Test control: from now on every file comes to a stop after so many of
    /// its pieces ([`FakeMatrix::PIECE`]); with 0 not even its beginning
    /// comes. One that a phone uploads does so as well, in the pieces that it
    /// gives, and after the last one its answer takes one more. With `None`
    /// all of them go on.
    pub fn stop_files_after(&self, pieces: Option<usize>) {
        self.lock().files.stop_after = pieces;
    }

    /// Test control: from now on whoever asks for a file, or waits for more of
    /// one, gets `error`, and so does who uploads one or says what shows one.
    /// With `None` the files come and go again.
    pub fn fail_files(&self, error: Option<UsirError>) {
        self.lock().files.fail = error;
    }

    /// Test control: the server answers the next uploads with `errors`, each
    /// once it has got all of the file, and keeps nothing of them.
    pub fn refuse_uploads(&self, errors: impl IntoIterator<Item = UsirError>) {
        self.lock().files.refusals.extend(errors);
    }

    /// Test control: while this is so, uploads break off for the phone when the
    /// server has got everything, and it does not come to an end with them:
    /// their addresses take no other file, and have none yet. Afterwards the
    /// files are there.
    pub fn cut_off_uploads(&self, cuts_off: bool) {
        let mut server = self.lock();
        let files = &mut server.files;
        files.cuts_off = cuts_off;
        if !cuts_off {
            for (uri, file) in std::mem::take(&mut files.unfinished) {
                if let Some(address) = files.addresses.get_mut(&uri) {
                    address.file = Some(file);
                }
            }
        }
    }

    /// Test control: from now on the server keeps a new file only for so long
    /// when nobody confirms it (`media.claim_ttl_s`).
    pub fn set_files_wait(&self, wait: Duration) {
        self.lock().files.wait = Some(wait);
    }

    /// Test control: from now on the server does not say how large a file is
    /// that somebody asks for.
    pub fn hide_file_sizes(&self) {
        self.lock().files.hides_sizes = true;
    }

    /// Test control: the files that somebody has asked the server for so far,
    /// in order.
    pub fn files_asked_for(&self) -> Vec<MediaUri> {
        let of = |request: FileRequest| match request {
            FileRequest::Download(uri) => Some(uri),
            _ => None,
        };
        self.file_requests().into_iter().filter_map(of).collect()
    }

    /// Test control: everything about files that somebody has asked the server
    /// for so far, in order.
    pub fn file_requests(&self) -> Vec<FileRequest> {
        self.lock().files.requests.clone()
    }

    /// Somebody asks for something.
    pub(crate) fn note_file_request(&self, request: FileRequest) {
        self.lock().files.requests.push(request);
    }

    /// Waits until this piece of a file comes, the first one being 0.
    async fn piece_comes(&self, number: usize) -> Result<()> {
        loop {
            // Counts from before the look at the server.
            let changed = self.changed.notified();
            {
                let server = self.lock();
                server.network.reach()?;
                if let Some(error) = &server.files.fail {
                    return Err(error.clone());
                }
                if server.files.stop_after.is_none_or(|pieces| number < pieces) {
                    return Ok(());
                }
            }
            changed.await;
        }
    }

    /// Test control: the media type and the bytes that the server has at
    /// `uri`.
    pub fn file_at(&self, uri: &MediaUri) -> Option<(String, Vec<u8>)> {
        let server = self.lock();
        let has = server.files.has(uri, server.clock.now());
        let address = server.files.addresses.get(uri).filter(|_| has)?;
        let (file, media_type) = address.file.as_ref()?;
        Some((media_type.clone(), file.to_vec()))
    }

    /// Test control: `file` is one of those of the community whose space is
    /// `space`, though nobody can have it.
    pub(crate) fn add_file(&self, space: &RoomId, file: CommunityFile) {
        let mut server = self.lock();
        let community = CommunityRef {
            server_name: server.name.clone(),
            space_id: space.clone(),
        };
        let claim = Claim {
            uri: file.uri,
            user: file.user_id,
            used_for: MediaUse::Community(community, file.used_for),
            room: None,
            size: file.size,
            declared: file.uploaded,
            wait: FILES_WAIT,
            confirmed: true,
            event: file.event_id,
        };
        server.files.claims.insert(file.claim_id, claim);
    }

    /// The files of the community whose space is `space`, by the names of
    /// their claims.
    pub(crate) fn files_in(&self, space: &RoomId) -> BTreeMap<String, CommunityFile> {
        let server = self.lock();
        let claims = server.files.claims(server.clock.now());
        let there = claims.filter_map(|(id, claim)| match &claim.used_for {
            MediaUse::Community(community, used_for) if community.space_id == *space => Some(CommunityFile {
                claim_id: id.clone(),
                uri: claim.uri.clone(),
                used_for: used_for.clone(),
                size: claim.size,
                user_id: claim.user.clone(),
                uploaded: claim.declared,
                event_id: claim.event.clone(),
            }),
            _ => None,
        });
        there.map(|file| (file.claim_id.clone(), file)).collect()
    }

    /// How many bytes the files of `user` take.
    pub(crate) fn file_space_of(&self, user: &UserId) -> u64 {
        let server = self.lock();
        server.files.space_of(server.clock.now(), |claim| claim.user == *user)
    }

    /// `largest` is the size of the largest file that the server takes.
    pub(crate) fn declare_file(
        &self,
        user: &UserId,
        declaration: &MediaDeclaration,
        largest: u64,
        limits: FileLimits,
    ) -> Result<MediaClaim> {
        let mut server = self.lock();
        let now = server.clock.now();
        let MediaDeclaration {
            uri, used_for, size, ..
        } = declaration;
        let invalid = || refused(USIR_MEDIA_ADDRESS_INVALID, json!({}));
        let room = server.room_for_file(user, used_for)?;
        if *size > largest {
            return Err(refused(USIR_MEDIA_TOO_LARGE, json!({ "max_bytes": largest })));
        }
        let known = server.files.claims(now).find(|(_, claim)| claim.uri == *uri);
        if let Some((id, claim)) = known {
            let claim = claim.says(user, declaration).then(|| MediaClaim {
                id: id.clone(),
                valid_for: claim.valid_for(now),
            });
            return claim.ok_or_else(invalid);
        }
        let address = server.files.addresses.get(uri);
        if !address.is_some_and(|address| address.owner.as_ref() == Some(user) && address.waits(now)) {
            return Err(invalid());
        }
        let claim = Claim {
            uri: uri.clone(),
            user: user.clone(),
            used_for: used_for.clone(),
            room,
            size: *size,
            declared: now,
            wait: server.files.wait.unwrap_or(FILES_WAIT),
            confirmed: false,
            event: None,
        };
        let own = server.files.space_of(now, |other| other.user == *user);
        let of_the_community = claim.space().map(|space| {
            let used = server.files.space_of(now, |other| other.space() == Some(space));
            ("community", limits.community, used)
        });
        for (scope, limit, used) in [Some(("account", limits.account, own)), of_the_community]
            .into_iter()
            .flatten()
        {
            if used + size > limit {
                let params = json!({ "scope": scope, "limit_bytes": limit, "used_bytes": used });
                return Err(refused(USIR_MEDIA_QUOTA_EXCEEDED, params));
            }
        }
        let made = MediaClaim {
            id: format!("mc_{:08}", server.next()),
            valid_for: claim.wait,
        };
        server.files.claims.insert(made.id.clone(), claim);
        Ok(made)
    }

    pub(crate) fn confirm_file(
        &self,
        user: &UserId,
        claim_id: &str,
        shown_by: Option<(&RoomId, &EventId)>,
    ) -> Result<()> {
        let mut server = self.lock();
        if let Some(error) = &server.files.fail {
            return Err(error.clone());
        }
        let now = server.clock.now();
        let unknown = || refused(USIR_MEDIA_CLAIM_NOT_FOUND, json!({}));
        let claim = server.files.claims.get(claim_id);
        let claim = claim.filter(|claim| claim.user == *user).ok_or_else(unknown)?;
        if claim.confirmed {
            return Ok(());
        }
        if claim.is_over(now) {
            return Err(refused(USIR_MEDIA_CLAIM_EXPIRED, json!({})));
        }
        if !server.files.has(&claim.uri, now) {
            return Err(unknown());
        }
        if !server.is_shown(claim, shown_by) {
            return Err(invalid_param());
        }
        if let Some(claim) = server.files.claims.get_mut(claim_id) {
            claim.confirmed = true;
            claim.event = shown_by.map(|(_, event)| event.clone());
        }
        Ok(())
    }

    pub(crate) fn release_file(&self, user: &UserId, claim_id: &str) -> Result<()> {
        let mut server = self.lock();
        let now = server.clock.now();
        let claim = server.files.claims.get(claim_id).filter(|claim| !claim.is_over(now));
        let manages = |space: &RoomId| server.community(space).is_some_and(|known| known.is_managed_by(user));
        let may = claim.is_some_and(|claim| claim.user == *user || claim.space().is_some_and(manages));
        if !may {
            return Err(refused(USIR_MEDIA_CLAIM_NOT_FOUND, json!({})));
        }
        server.files.delete(claim_id);
        Ok(())
    }
}

impl FakeMatrixClient {
    pub(super) fn reserve(&self) -> Result<MediaUri> {
        self.server.note_file_request(FileRequest::Reserve);
        self.server.over_network(|| {
            let mut server = self.server.lock();
            let (user, _) = self.me(&server)?;
            server.reserve_file(&user)
        })
    }

    pub(super) async fn upload(
        &self,
        to: &MediaUri,
        media_type: &str,
        size: u64,
        mut bytes: MediaStream,
    ) -> Result<()> {
        self.me(&self.server.lock())?;
        if !media_type.bytes().all(|b| (b' '..=b'~').contains(&b)) {
            return Err(UsirError::invalid_input("not a media type"));
        }
        self.server.note_file_request(FileRequest::Upload(to.clone()));
        let (mut file, mut pieces) = (Vec::new(), 0);
        self.server.piece_comes(pieces).await?;
        // As with HTTP, nobody asks for more than there is said to be.
        while (file.len() as u64) < size
            && let Some(piece) = bytes.try_next().await?
        {
            file.extend(piece);
            pieces += 1;
            self.server.piece_comes(pieces).await?;
        }
        if file.len() as u64 != size {
            return Err(UsirError::invalid_input("the file has another size"));
        }
        self.server.over_network(|| {
            let mut server = self.server.lock();
            let (user, _) = self.me(&server)?;
            match server.files.refusals.pop_front() {
                Some(error) => Err(error),
                None => server.take_file(&user, to, media_type, file),
            }
        })
    }

    pub(super) async fn download(&self, from: &MediaUri) -> Result<MediaDownload> {
        self.me(&self.server.lock())?;
        self.server.note_file_request(FileRequest::Download(from.clone()));
        self.server.piece_comes(0).await?;
        let file = self.server.over_network(|| self.server.lock().give_file(from))?;
        let (server, size) = (self.server.clone(), file.len());
        let says_size = !server.lock().files.hides_sizes;
        let pieces = stream::iter((0..size).step_by(FakeMatrix::PIECE).enumerate());
        let bytes = pieces.then(move |(number, start)| {
            let (server, file) = (server.clone(), file.clone());
            async move {
                if number > 0 {
                    server.piece_comes(number).await?;
                }
                Ok(file[start..file.len().min(start + FakeMatrix::PIECE)].to_vec())
            }
        });
        Ok(MediaDownload {
            size: says_size.then_some(size as u64),
            bytes: bytes.boxed(),
        })
    }
}
