// SPDX-License-Identifier: AGPL-3.0-only

//! What the server still has to hear about the files that it keeps for the
//! account: which event shows one, so that it stays for as long as that, and
//! which ones no event will show. Without a word it deletes a file after a
//! day.
//!
//! The archive has a record for each of these until the server has heard it.

use std::collections::BTreeSet;
use std::future::pending;
use std::pin::pin;
use std::time::Duration;

use futures::{StreamExt, stream};
use serde::{Deserialize, Serialize};
use usir_types::archive::{ArchiveChange, FileOwner, FileRecord, Mutation};
use usir_types::media::MediaClaim;
use usir_types::{ConversationId, ErrorKind, EventId, MessageId, Result, RoomId, Timestamp, UsirError};

use crate::media::{Media, Parts};
use crate::upload::{Address, MODULE, note};

/// The keys of the records about files that an event shows, before the name of
/// the claim.
const SHOWN: &str = "shown/";

/// The keys of those about files that none will show.
const UNUSED: &str = "unused/";

/// How many of them the server hears at a time.
const AT_ONCE: usize = 4;

/// How long until the next try after the first one that failed. After each
/// further one it is twice as long.
const FIRST_WAIT: Duration = Duration::from_secs(1);

/// The longest of these waits.
const LONGEST_WAIT: Duration = Duration::from_secs(600);

/// How long the server has to keep a file at least for a message that is still
/// to go out: it has to be there for its confirmation, too.
const LONG_ENOUGH: Duration = Duration::from_secs(60 * 60);

/// What the server keeps space for.
#[derive(Clone, Serialize, Deserialize)]
pub(crate) struct Claim {
    pub(crate) id: String,
    /// Until when, if it does not hear anything.
    pub(crate) until: Timestamp,
    /// Until when a message with the file can go out for the first time.
    pub(crate) send_by: Timestamp,
}

impl Claim {
    /// What the server says about a file at `now`.
    pub(crate) fn new(claim: MediaClaim, now: Timestamp) -> Self {
        let MediaClaim { id, valid_for } = claim;
        // Operators can have it wait for less than that.
        let rest = LONG_ENOUGH.min(valid_for / 2);
        Self {
            id,
            until: now.saturating_add(valid_for),
            send_by: now.saturating_add(valid_for - rest),
        }
    }

    /// The server has the file since `now`. The message gets at least half of
    /// the time that is left then: where an upload takes that long, another
    /// one would not be there any sooner.
    pub(crate) fn has_its_file(&mut self, now: Timestamp) {
        let left = self.until.saturating_duration_since(now);
        self.send_by = self.send_by.max(now.saturating_add(left / 2));
    }
}

/// What a record says besides the name of the claim.
#[derive(Serialize, Deserialize)]
struct Word {
    until: Timestamp,
    /// The event that shows the file, and its room.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    by: Option<(RoomId, EventId)>,
}

/// Has the server hear that no event will show the file of `claim`.
pub(crate) fn release(claim: &Claim) -> Result<Mutation> {
    unused(&claim.id, claim.until)
}

fn unused(claim: &str, until: Timestamp) -> Result<Mutation> {
    record(format!("{UNUSED}{claim}"), Some(Word { until, by: None }))
}

/// Notes that `event` shows `file`. Nothing more has to happen for that then.
fn shown(file: &FileRecord, room: &RoomId, event: &EventId) -> Result<Vec<Mutation>> {
    let mut mutations = vec![note(file.id.clone(), None)];
    if let Some(claim) = Address::of(file).and_then(|at| at.claim) {
        let (until, by) = (claim.until, Some((room.clone(), event.clone())));
        mutations.push(record(format!("{SHOWN}{}", claim.id), Some(Word { until, by }))?);
    }
    Ok(mutations)
}

/// Notes that nothing will show `file`. Nothing more has to happen for that
/// then.
fn unshown(file: &FileRecord) -> Result<Vec<Mutation>> {
    let mut mutations = vec![note(file.id.clone(), None)];
    if let Some(claim) = Address::of(file).and_then(|at| at.claim) {
        mutations.push(release(&claim)?);
    }
    Ok(mutations)
}

fn record(key: String, word: Option<Word>) -> Result<Mutation> {
    let value = word.map(|word| serde_json::to_vec(&word)).transpose();
    Ok(Mutation::SetRecord {
        module: MODULE.to_owned(),
        key,
        value: value.map_err(|e| UsirError::internal(format!("note a claim: {e}")))?,
    })
}

impl Media {
    /// What notes that the server has taken an event that shows the files of a
    /// message: for the commit that notes the same about the message. The
    /// server hears of it from [`Self::run`].
    ///
    /// Only for messages whose event the archive does not have, as in a
    /// direct chat, where one can go out as several, and for one that its user
    /// takes back, whose files go from the archive with that. It does not take
    /// long to find out about the others. From then on [`Self::upload`]
    /// uploads everything anew.
    ///
    /// # Errors
    ///
    /// When the archive cannot be read.
    pub async fn shown(
        &self,
        conversation: &ConversationId,
        message: &MessageId,
        room: &RoomId,
        event: &EventId,
    ) -> Result<Vec<Mutation>> {
        let files = self.noted(conversation, message).await?;
        let mutations: Result<Vec<_>> = files.iter().map(|file| shown(file, room, event)).collect();
        Ok(mutations?.concat())
    }

    /// What has the server delete the files of a message that no event shows:
    /// it never went out, or got to the others in another way. For the commit
    /// that deletes it, or says so about it. The server hears of it from
    /// [`Self::run`], and from then on [`Self::upload`] uploads everything
    /// anew.
    ///
    /// When somebody is still at [`Self::upload`] with it this stops them
    /// first, and nobody may begin with that anew before the commit. It waits
    /// until they have heard, so whoever drives the upload has to go on with
    /// that meanwhile, or drop it before.
    ///
    /// # Errors
    ///
    /// When the archive cannot be read.
    pub async fn let_go(&self, conversation: &ConversationId, message: &MessageId) -> Result<Vec<Mutation>> {
        self.expected.stop_upload(conversation, message).await;
        let files = self.noted(conversation, message).await?;
        let mutations: Result<Vec<_>> = files.iter().map(unshown).collect();
        Ok(mutations?.concat())
    }

    /// The files of a message with which something is still to be done.
    async fn noted(&self, conversation: &ConversationId, message: &MessageId) -> Result<Vec<FileRecord>> {
        let messages = std::slice::from_ref(message);
        let mut files = self.parts.archive.files_of(conversation, messages).await?;
        files.retain(|file| file.notes.contains_key(MODULE));
        Ok(files)
    }

    /// Tells the server now what it still has to hear about files: it can be
    /// that this phone does not come back for a day. Can be dropped anywhere;
    /// what is left then has its turn when [`Self::run`] begins again.
    ///
    /// # Errors
    ///
    /// When the archive cannot be read, or the server has not heard all of it.
    pub async fn settle_all(&self) -> Result<()> {
        self.tell_all_but(&mut BTreeSet::new()).await
    }

    /// Tells the server what it has to hear, but for the records in `failed`.
    /// Those that it does not hear now come to them.
    async fn tell_all_but(&self, failed: &mut BTreeSet<String>) -> Result<()> {
        let archive = &self.parts.archive;
        for file in archive.noted_files(MODULE).await? {
            if let Some((room, event)) = self.event_of(&file).await? {
                archive.commit(shown(&file, &room, &event)?).await?;
            }
        }
        let mut records = archive.records(MODULE, "").await?;
        records.retain(|(key, _)| !failed.contains(key));
        let told = stream::iter(records).map(async |(key, value)| {
            let answer = self.tell(&key, &value).await;
            answer.map_err(|error| (key, error))
        });
        let mut told = pin!(told.buffer_unordered(AT_ONCE));
        let mut all = Ok(());
        while let Some(one) = told.next().await {
            if let Err((key, error)) = one {
                failed.insert(key);
                all = Err(error);
            }
        }
        all
    }

    /// The event in a channel that shows `file`, if the archive has it.
    async fn event_of(&self, file: &FileRecord) -> Result<Option<(RoomId, EventId)>> {
        let FileOwner::Message { conversation, id, .. } = &file.owner else {
            return Ok(None);
        };
        let message = self.parts.archive.message(conversation, id).await?;
        let Some(event) = message.and_then(|message| message.event_id) else {
            return Ok(None);
        };
        let conversation = self.parts.archive.conversation(conversation).await?;
        let room = conversation.and_then(|conversation| conversation.room_id);
        Ok(room.map(|room| (room, event)))
    }

    /// Tells the server what the record at `key` says, which goes then.
    async fn tell(&self, key: &str, value: &[u8]) -> Result<()> {
        let Parts {
            server, archive, clock, ..
        } = &self.parts;
        let mut mutations = vec![record(key.to_owned(), None)?];
        if let Ok(Word { until, by }) = serde_json::from_slice(value) {
            let by = by.as_ref().map(|(room, event)| (room, event));
            let shown = key.strip_prefix(SHOWN);
            let answer = match (shown, key.strip_prefix(UNUSED)) {
                (Some(claim), _) => server.confirm_media(claim, by).await,
                (_, Some(claim)) => server.release_media(claim).await,
                (None, None) => Ok(()),
            };
            match answer {
                // There is no such claim any more.
                Err(error) if error.kind == ErrorKind::NotFound || until <= clock.now() => {}
                // The event was deleted before the server heard of this, so
                // nobody sees the file any more.
                Err(error) if error.kind == ErrorKind::InvalidInput => {
                    mutations.push(unused(shown.ok_or(error)?, until)?);
                }
                answer => answer?,
            }
        }
        archive.commit(mutations).await?;
        Ok(())
    }

    /// Tells the server what it has to hear about files as soon as there is
    /// something, until this is dropped.
    pub(crate) async fn keep_telling(&self) {
        let Parts {
            archive,
            clock,
            connectivity,
            ..
        } = &self.parts;
        let mut changes = archive.changes();
        let mut network = connectivity.subscribe();
        // The first one is what it is now.
        let mut is_online = network.next().await.is_some_and(|state| state.is_online());
        // What it did not hear, how often in a row that was so, and when it is
        // told again. What is new does not wait for that.
        let (mut failed, mut failures, mut again) = (BTreeSet::new(), 0_u32, None);
        loop {
            if is_online {
                if again.is_none_or(|again| again <= clock.now()) {
                    (failed, again) = (BTreeSet::new(), None);
                }
                let is_heard = self.tell_all_but(&mut failed).await.is_ok() && failed.is_empty();
                if is_heard {
                    failures = 0;
                } else if again.is_none() {
                    let wait = FIRST_WAIT.saturating_mul(1 << failures.min(16)).min(LONGEST_WAIT);
                    (failures, again) = (failures + 1, Some(clock.now().saturating_add(wait)));
                }
            }
            let wait = again.filter(|_| is_online);
            let wait = wait.map(|again| again.saturating_duration_since(clock.now()));
            let mut its_time = pin!(async {
                match wait {
                    Some(wait) => clock.sleep(wait).await,
                    None => pending().await,
                }
            });
            loop {
                tokio::select! {
                    // Whether there is a network has to be known first.
                    biased;
                    Some(state) = network.next() => {
                        is_online = state.is_online();
                        // Another one may get through where the last did not.
                        (failures, again) = (0, None);
                        break;
                    }
                    Some(changes) = changes.next() => {
                        if changes.iter().any(may_bring_news) {
                            break;
                        }
                    }
                    () = &mut its_time => break,
                }
            }
        }
    }
}

/// Whether the server may have to hear something since this change: the event
/// of a message has become known, or there is another record.
fn may_bring_news(change: &ArchiveChange) -> bool {
    match change {
        ArchiveChange::MessageUpdated { .. } => true,
        ArchiveChange::RecordChanged { module, .. } => module == MODULE,
        _ => false,
    }
}
