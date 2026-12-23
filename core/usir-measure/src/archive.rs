// SPDX-License-Identifier: AGPL-3.0-only

//! An archive with years of messages, on a phone: how long the app takes to
//! start with it, to open chats, to page through them and to take in new
//! messages (docs/verification/08). The messages are made up and the same on
//! every phone.
//!
//! It takes two starts of the app. [`fill`] makes the archive in the first
//! one, which ends as most do on a phone: the system stops the app, and the
//! archive is never closed. [`look`] then opens it as an app that has just
//! started, and does what a user does.

use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

use serde_json::json;
use usir_types::archive::{ConversationKind, ConversationRecord, MessageRecord, Mutation, Window, codes};
use usir_types::{Archive, Clock, ConversationId, ErrorKind, EventId, MessageId, Result, Timestamp, UserId, UsirError};

use crate::{Measurement, Record, timed};

const CONVERSATIONS: usize = 500;
/// Messages that a screen shows at once, and that one step up brings.
const PAGE: usize = 50;
/// Conversations that a screen shows at once.
const SCREEN: usize = 15;
/// One commit while history comes in.
const BATCH: usize = 200;
/// How many messages come in one by one, and how many jumps there are.
const TIMES: usize = 500;
/// Three years of messages, up to 2026-12-22.
const START: i64 = 1_703_203_200_000;
const YEARS: i64 = 3 * 365 * 24 * 3_600_000;

/// The phone has room for an archive of `messages` messages in `dir`, and
/// some to spare. Fails with [`codes::STORAGE_FULL`] when it does not.
pub fn check_space(dir: &Path, messages: usize) -> Result<()> {
    // About 600 bytes a message in the file, and the same again for a while
    // in its log when a large conversation goes.
    let needed = messages as u64 * 1200 + (200 << 20);
    let disk =
        rustix::fs::statvfs(dir).map_err(|error| UsirError::internal(format!("the free space: {}", error.kind())))?;
    if disk.f_bavail.saturating_mul(disk.f_frsize) >= needed {
        return Ok(());
    }
    Err(UsirError::new(
        ErrorKind::Conflict,
        codes::STORAGE_FULL,
        format!("measuring needs {} MB", needed >> 20),
    ))
}

// -- the content ------------------------------------------------------------------

/// Numbers that look random and are the same everywhere (splitmix64).
struct Dice(u64);

impl Dice {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }

    fn below(&mut self, limit: usize) -> usize {
        (self.next() % limit as u64) as usize
    }

    /// Text of a few characters mostly, now and then of some hundred.
    fn text(&mut self) -> String {
        const CHARACTERS: &str =
            "今天晚上一起读书吗好的我们在图书馆门口见面周末去爬山怎么样可以啊记得带水天气不错谢谢大家收到明白没问题";
        let characters: Vec<char> = CHARACTERS.chars().collect();
        let length = match self.below(20) {
            0 => 100 + self.below(500),
            1..=4 => 30 + self.below(70),
            _ => 2 + self.below(28),
        };
        (0..length).map(|_| characters[self.below(characters.len())]).collect()
    }
}

fn conversation_id(number: usize) -> ConversationId {
    ConversationId::new(format!("!conversation{number:04}abcdefghijklm:usir.test"))
}

fn conversation(number: usize, last_activity: i64) -> Mutation {
    Mutation::PutConversation(ConversationRecord {
        id: conversation_id(number),
        kind: if number.is_multiple_of(3) {
            ConversationKind::Channel
        } else {
            ConversationKind::Direct
        },
        room_id: None,
        last_activity: Timestamp::from_millis(last_activity),
        data: json!({ "name": format!("会话 {number}"), "avatar": null, "muted": false }),
    })
}

/// The message `number` of the archive, as one that came through a server.
fn message(dice: &mut Dice, conversation: usize, number: usize, at: i64) -> Mutation {
    let id = format!("019b2a4e-7c1d-7a3b-{:04x}-{number:012x}", dice.below(1 << 16));
    let content = json!({
        "msgtype": "m.text",
        "body": dice.text(),
        "org.usir.dm": { "v": 1, "id": id, "seq": number, "epoch": 0, "clock": at },
    });
    Mutation::InsertMessage(MessageRecord {
        conversation: conversation_id(conversation),
        id: MessageId::new(id),
        sender: UserId::new(format!("@member{:05}:usir.test", dice.below(2000))),
        timestamp: Timestamp::from_millis(at),
        event_id: Some(EventId::new(format!("$event{number:038}"))),
        content,
    })
}

/// A few conversations have most of the messages: conversation `n` gets
/// about one part in `n + 1`.
struct Shares(Vec<usize>);

impl Shares {
    fn new() -> Self {
        let mut sum = 0;
        let shares = (0..CONVERSATIONS).map(|n| {
            sum += 1_000_000 / (n + 1);
            sum
        });
        Self(shares.collect())
    }

    fn pick(&self, dice: &mut Dice) -> usize {
        let point = dice.below(self.0[CONVERSATIONS - 1]);
        self.0.partition_point(|&share| share <= point)
    }
}

// -- the steps --------------------------------------------------------------------

/// Fills `archive`, which is empty, with `messages` messages in the order
/// they came in, all conversations mixed, and then takes in some more one by
/// one. `written` hears how many there are after each commit.
///
/// Leaves the archive open. The caller does the same until the app ends: what
/// a closed archive has put away, the next start finds in its log.
#[allow(clippy::disallowed_methods, reason = "it measures real time")]
pub async fn fill(
    archive: &dyn Archive,
    messages: usize,
    clock: &dyn Clock,
    record: Record<'_>,
    written: &mut (dyn FnMut(usize) + Send),
) -> Result<()> {
    let mut dice = Dice(2);
    let shares = Shares::new();
    archive
        .commit((0..CONVERSATIONS).map(|n| conversation(n, START)).collect())
        .await?;
    let (mut total, mut slowest) = (Duration::ZERO, Duration::ZERO);
    for first in (0..messages).step_by(BATCH) {
        let last = messages.min(first + BATCH);
        let mut batch = Vec::with_capacity(BATCH);
        for number in first..last {
            let at = START + YEARS / messages as i64 * number as i64;
            let to = shares.pick(&mut dice);
            batch.push(message(&mut dice, to, number, at));
        }
        let begin = Instant::now();
        archive.commit(batch).await?;
        let took = begin.elapsed();
        total += took;
        slowest = slowest.max(took);
        written(last);
    }
    // The list shows the conversations with the latest message first.
    let mut latest = Vec::new();
    for n in 0..CONVERSATIONS {
        let last = page(archive, n, Window::Latest { limit: 1 }).await?;
        latest.extend(last.iter().map(|last| conversation(n, last.timestamp.as_millis())));
        latest.push(unread(n, n % 4));
    }
    archive.commit(latest).await?;
    record(Measurement::took("archive_fill", total, clock));
    record(Measurement::took("archive_fill_slowest", slowest, clock));

    for n in 0..TIMES {
        let to = dice.below(CONVERSATIONS);
        let at = START + YEARS + n as i64;
        let new = vec![
            message(&mut dice, to, messages + n, at),
            conversation(to, at),
            unread(to, n),
        ];
        timed(clock, record, "archive_receive", None, archive.commit(new)).await?;
    }
    Ok(())
}

/// Opens the archive that [`fill`] left, in an app that has just started, and
/// does what the user does. Deletes a conversation at the end, so the next
/// time takes a new archive.
#[allow(clippy::disallowed_methods, reason = "it measures real time")]
pub async fn look(
    open: impl Future<Output = Result<Arc<dyn Archive>>>,
    clock: &dyn Clock,
    record: Record<'_>,
) -> Result<()> {
    const LARGEST: usize = 0;
    let begin = Instant::now();
    let archive = timed(clock, record, "archive_open", None, open).await?;
    let archive = &*archive;
    let list = archive.conversations().await?;
    archive.total_unread().await?;
    let (screen, others) = list.split_at(SCREEN.min(list.len()));
    previews(archive, screen).await?;
    record(Measurement::took("archive_list", begin.elapsed(), clock));
    timed(clock, record, "archive_other_previews", None, previews(archive, others)).await?;

    // The first time, nothing of the conversation is in memory yet.
    let shown = page(archive, LARGEST, Window::Latest { limit: PAGE });
    let shown = timed(clock, record, "archive_first_chat", None, shown).await?;
    if let Some(oldest) = shown.first() {
        let up = page(archive, LARGEST, before(oldest, PAGE));
        timed(clock, record, "archive_first_page", None, up).await?;
    }

    for n in 0..CONVERSATIONS {
        let shown = page(archive, n, Window::Latest { limit: PAGE });
        timed(clock, record, "archive_chat", None, shown).await?;
    }

    // Up to the beginning of the largest conversation, and then to places
    // anywhere in it.
    let mut places = Vec::new();
    let mut oldest = page(archive, LARGEST, Window::Latest { limit: 1 }).await?.pop();
    while let Some(place) = oldest {
        let up = page(archive, LARGEST, before(&place, PAGE));
        oldest = timed(clock, record, "archive_page", None, up).await?.into_iter().next();
        places.push(place);
    }
    let mut dice = Dice(3);
    for _ in 0..TIMES.min(places.len()) {
        let anchor = places[dice.below(places.len())].id.clone();
        let there = page(archive, LARGEST, Window::After { anchor, limit: PAGE });
        timed(clock, record, "archive_jump", None, there).await?;
    }

    timed(clock, record, "archive_export", None, export(archive)).await?;
    let largest = vec![Mutation::DeleteConversation(conversation_id(LARGEST))];
    timed(clock, record, "archive_delete_chat", None, archive.commit(largest)).await?;
    Ok(())
}

/// The unread count and the latest message of each.
async fn previews(archive: &dyn Archive, conversations: &[ConversationRecord]) -> Result<()> {
    for conversation in conversations {
        archive.unread(&conversation.id).await?;
        archive.messages(&conversation.id, Window::Latest { limit: 1 }).await?;
    }
    Ok(())
}

/// Everything once, as for a backup file.
async fn export(archive: &dyn Archive) -> Result<()> {
    let mut last = None;
    loop {
        last = archive.export(last.as_ref(), 1000).await?.pop();
        if last.is_none() {
            return Ok(());
        }
    }
}

async fn page(archive: &dyn Archive, conversation: usize, window: Window) -> Result<Vec<MessageRecord>> {
    archive.messages(&conversation_id(conversation), window).await
}

fn before(message: &MessageRecord, limit: usize) -> Window {
    Window::Before {
        anchor: message.id.clone(),
        limit,
    }
}

fn unread(conversation: usize, count: usize) -> Mutation {
    Mutation::SetUnread {
        conversation: conversation_id(conversation),
        count: count as u32,
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use usir_testkit::archive::MemoryArchive;
    use usir_testkit::clock::ManualClock;

    use super::*;

    #[test]
    fn every_step_of_a_run() {
        const MESSAGES: usize = 1200;
        let clock = ManualClock::default();
        let archive = Arc::new(MemoryArchive::default());
        let mut steps: BTreeMap<&str, usize> = BTreeMap::new();
        let mut record = |step: Measurement| {
            assert_eq!(step.error, None);
            *steps.entry(step.step).or_default() += 1;
        };
        let mut progress = Vec::new();
        futures::executor::block_on(async {
            let written = &mut |count| progress.push(count);
            fill(&*archive, MESSAGES, &clock, &mut record, written).await.unwrap();
            assert_eq!(archive.conversations().await.unwrap().len(), CONVERSATIONS);
            let opened: Arc<dyn Archive> = archive.clone();
            look(async { Ok(opened) }, &clock, &mut record).await.unwrap();
            assert_eq!(archive.conversations().await.unwrap().len(), CONVERSATIONS - 1);
        });
        assert_eq!(progress.len(), MESSAGES / BATCH);
        assert_eq!(progress.last(), Some(&MESSAGES));

        let pages = steps.remove("archive_page").unwrap();
        assert!((3..20).contains(&pages), "{pages}");
        assert_eq!(steps.remove("archive_jump"), Some(pages));
        assert_eq!(steps.remove("archive_receive"), Some(TIMES));
        assert_eq!(steps.remove("archive_chat"), Some(CONVERSATIONS));
        assert!(steps.values().all(|&times| times == 1), "{steps:?}");
        assert_eq!(
            steps.into_keys().collect::<Vec<_>>(),
            [
                "archive_delete_chat",
                "archive_export",
                "archive_fill",
                "archive_fill_slowest",
                "archive_first_chat",
                "archive_first_page",
                "archive_list",
                "archive_open",
                "archive_other_previews",
            ]
        );
    }

    #[test]
    fn needs_room_for_the_archive() {
        let dir = std::env::temp_dir();
        assert_eq!(check_space(&dir, 1), Ok(()));
        // More than any disk has.
        let error = check_space(&dir, 1 << 50).unwrap_err();
        assert_eq!(error.code, codes::STORAGE_FULL);
    }
}
