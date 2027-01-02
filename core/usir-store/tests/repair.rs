// SPDX-License-Identifier: AGPL-3.0-only

//! What a repair brings back of an archive whose file has lost some of its
//! pages (ADR 0014, item 6).

mod common;

use std::collections::{BTreeMap, BTreeSet};
use std::sync::atomic::{AtomicUsize, Ordering};

use common::{TestArchive, message};
use serde_json::json;
use usir_store::{Repaired, SqlArchive};
use usir_testkit::block_on;
use usir_testkit::platform::SeededRng;
use usir_types::archive::{
    ConversationKind, ConversationRecord, FileOwner, FileRecord, FileRole, Marks, MessageRecord, Mutation, Window,
    codes,
};
use usir_types::{Archive, ConversationId, EventId, FileId, MessageId, Result, Rng, RoomId, SecretBytes, SecretStore};
use usir_types::{ErrorKind, Timestamp};

const PAGE: usize = 4096;

/// How many bytes in a row are changed in a damaged page.
const HOLE: usize = 16;

/// Damages the page `number` of a file, counted from 1.
fn damage(file: &mut [u8], number: usize) {
    let middle = number * PAGE - PAGE / 2;
    file[middle..middle + HOLE].iter_mut().for_each(|byte| *byte = !*byte);
}

fn direct(number: usize) -> ConversationId {
    ConversationId::of_direct_chat(&RoomId::new(format!("!chat{number}:a.usir.test")))
}

fn channel(number: usize) -> ConversationId {
    ConversationId::of_channel(&RoomId::new(format!("!channel{number}:a.usir.test")))
}

fn row_of(id: &ConversationId, number: usize) -> ConversationRecord {
    let (kind, room) = match id.room_of_direct_chat() {
        Some(room) => (ConversationKind::Direct, room),
        None => {
            let room = id.as_str().trim_start_matches("channel/");
            (ConversationKind::Channel, RoomId::new(room))
        }
    };
    ConversationRecord {
        id: id.clone(),
        kind,
        room_id: Some(room),
        last_activity: Timestamp::from_millis(number as i64),
        // As much as a module keeps there.
        data: json!({ "name": format!("Conversation {number}"), "about": "a".repeat(200) }),
    }
}

/// Fills `archive` with something for each of its tables: enough for several
/// pages each, and some messages that do not fit into one.
async fn fill(archive: &SqlArchive) -> Result<()> {
    let conversations: Vec<_> = (0..20).map(direct).chain((0..20).map(channel)).collect();
    let mut rows: Vec<_> = (conversations.iter().enumerate())
        .map(|(number, id)| Mutation::PutConversation(row_of(id, number)))
        .collect();
    rows.push(Mutation::SetUnread {
        conversation: direct(3),
        count: 7,
    });
    for number in 0..600_usize {
        let id = &conversations[number * number % conversations.len()];
        // Every fiftieth goes on in one page more, or in several.
        let length = if number.is_multiple_of(50) {
            1000 * (1 + number / 50)
        } else {
            40 + number % 90
        };
        let mut record = message(
            id.as_str(),
            &format!("m{number:03}"),
            1000 + number as i64,
            &"x".repeat(length),
        );
        if number.is_multiple_of(3) {
            record.event_id = Some(EventId::new(format!("$event{number}")));
        }
        if number.is_multiple_of(4) {
            let marks = Marks {
                stamp: Some(format!("stamp{number}")),
                ..Marks::default()
            };
            assert!(record.set_marks(&marks));
        }
        rows.push(Mutation::InsertMessage(record));
    }
    for number in 0..150 {
        rows.push(Mutation::SetSetting {
            key: format!("device.test{number}"),
            value: Some(json!({ "number": number, "text": "s".repeat(40) })),
        });
        rows.push(Mutation::SetRecord {
            module: "dm".to_owned(),
            key: format!("known/{number}"),
            value: Some(vec![number as u8; 100 + number]),
        });
    }
    archive.commit(rows).await?;
    for number in 0..40_usize {
        let mut writer = archive.create_file(None).await?;
        writer.write(format!("what is in the file {number}").as_bytes()).await?;
        writer.finish().await?;
        let id = writer.id().clone();
        let owner = match number.is_multiple_of(4) {
            true => FileOwner::Copy {
                name: format!("mxc://a.usir.test/{number}"),
            },
            false => FileOwner::Message {
                conversation: conversations[number * number % conversations.len()].clone(),
                id: MessageId::new(format!("m{number:03}")),
                role: FileRole::Picture,
            },
        };
        let mut rows = vec![Mutation::PutFile { id: id.clone(), owner }];
        rows.extend(number.is_multiple_of(2).then(|| Mutation::SetFileNote {
            id,
            module: "media".to_owned(),
            value: Some(json!({ "claim": number })),
        }));
        archive.commit(rows).await?;
    }
    Ok(())
}

/// Every single thing in an archive, by what it is.
type All = BTreeMap<Thing, String>;

async fn all_of(archive: &SqlArchive) -> Result<All> {
    let mut all = BTreeMap::new();
    for conversation in archive.conversations().await? {
        let id = conversation.id.clone();
        for message in archive.messages(&id, Window::Latest { limit: 10_000 }).await? {
            let thing = Thing::Message(id.clone(), message.id.clone());
            for file in archive.files_of(&id, std::slice::from_ref(&message.id)).await? {
                put_file(&mut all, file);
            }
            all.insert(thing, format!("{message:?}"));
        }
        let unread = archive.unread(&id).await?;
        all.insert(Thing::Conversation(id), format!("{conversation:?} {unread}"));
    }
    for number in 0..150 {
        let key = format!("device.test{number}");
        if let Some(value) = archive.setting(&key).await? {
            all.insert(Thing::Setting(key), value.to_string());
        }
    }
    for (key, value) in archive.records("dm", "").await? {
        all.insert(Thing::Record(key), format!("{value:?}"));
    }
    for number in (0..40).step_by(4) {
        if let Some(file) = archive.copied_file(&format!("mxc://a.usir.test/{number}")).await? {
            put_file(&mut all, file);
        }
    }
    Ok(all)
}

fn put_file(all: &mut All, mut file: FileRecord) {
    let notes = std::mem::take(&mut file.notes);
    all.extend((!notes.is_empty()).then(|| (Thing::Notes(file.id.clone()), format!("{notes:?}"))));
    all.insert(Thing::File(file.id.clone()), format!("{file:?}"));
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Thing {
    Conversation(ConversationId),
    Message(ConversationId, MessageId),
    Setting(String),
    Record(String),
    File(FileId),
    Notes(FileId),
}

/// Repairs the archive in `place`.
async fn repair(place: &TestArchive) -> Result<Repaired> {
    SqlArchive::repair(&place.config(), &place.keys, |_, _| Ok(()), |_| Vec::new()).await
}

/// The messages that `repaired` says to be lost.
fn said_to_be_lost(repaired: &Repaired) -> Vec<Thing> {
    let messages = repaired.lost.iter().map(|lost| {
        let conversation = lost.conversation.clone().expect("a conversation");
        Thing::Message(conversation, lost.id.clone())
    });
    let mut messages: Vec<_> = messages.collect();
    messages.sort();
    messages
}

/// Whether something of `kind` is not `after` as it was `before`.
fn has_changed(before: &All, after: &All, kind: fn(&Thing) -> bool) -> bool {
    before
        .iter()
        .any(|(thing, was)| kind(thing) && after.get(thing) != Some(was))
}

/// Fails unless what is there `after` was there before, as it is now. Only of
/// the row of a conversation may less be left. And unless `repaired` says what
/// can be lost of other things than messages. `false` when nothing of that is.
fn assert_nothing_new(before: &All, after: &All, repaired: &Repaired, when: &str) -> bool {
    for (thing, now) in after {
        let was = before.get(thing).unwrap_or_else(|| panic!("{when}: {thing:?} is new"));
        let is_bare = matches!(thing, Thing::Conversation(_)) && now.contains("data: Object {}");
        assert!(now == was || is_bare, "{when}: {thing:?} was {was} and is {now}");
    }
    let is_state = |thing: &Thing| matches!(thing, Thing::Record(_) | Thing::Conversation(_));
    let is_setting = |thing: &Thing| matches!(thing, Thing::Setting(_));
    let (state, settings) = (
        has_changed(before, after, is_state),
        has_changed(before, after, is_setting),
    );
    assert!(repaired.is_state_lost || !state, "{when}: a record is lost");
    assert!(repaired.are_settings_lost || !settings, "{when}: a setting is lost");
    (repaired.is_state_lost, repaired.are_settings_lost) == (state, settings)
}

/// What became of an archive with one damaged page.
struct Outcome {
    lost: Vec<Thing>,
    /// It opened all the same before it was repaired.
    has_opened: bool,
}

/// Damages the page `number` of `whole`, which has all of `before`, and repairs
/// it. Nothing is lost but what stood there, and the repair says exactly that,
/// as far as it says what there was.
async fn without_the_page(number: usize, whole: &TestArchive, before: &All) -> Outcome {
    let when = format!("page {number}");
    let place = TestArchive::with_key_of(whole).await;
    let mut file = std::fs::read(whole.file()).unwrap();
    damage(&mut file, number);
    std::fs::write(place.file(), &file).unwrap();
    place.put_contents(&whole.contents());
    let opened = place.open().await.map(drop);
    assert!(
        opened.as_ref().err().is_none_or(|e| e.code == codes::UNREADABLE),
        "{when}"
    );

    let repaired = repair(&place).await.unwrap_or_else(|e| panic!("{when}: {e}"));
    let archive = place.open().await.unwrap_or_else(|e| panic!("{when}: {e}"));
    let after = all_of(&archive).await.unwrap_or_else(|e| panic!("{when}: {e}"));
    assert_eq!(repaired.damaged_pages, 1, "{when}");
    assert!(
        assert_nothing_new(before, &after, &repaired, &when),
        "{when}: {repaired:?}"
    );
    let is_message = |thing: &&Thing| matches!(thing, Thing::Message(..));
    let lost: Vec<_> = before
        .keys()
        .filter(|thing| !after.contains_key(thing))
        .cloned()
        .collect();
    let messages: Vec<_> = lost.iter().filter(is_message).cloned().collect();
    assert_eq!(said_to_be_lost(&repaired), messages, "{when}");
    let messages = after.keys().filter(is_message).count();
    assert_eq!(repaired.messages, messages as u64, "{when}");

    let new = message(direct(0).as_str(), "new", 9000, "goes in as before");
    archive
        .commit(vec![Mutation::InsertMessage(new.clone())])
        .await
        .unwrap();
    assert_eq!(archive.message(&direct(0), &new.id).await.unwrap(), Some(new), "{when}");
    Outcome {
        lost,
        has_opened: opened.is_ok(),
    }
}

/// Every page of the file is damaged once.
#[test]
fn each_damaged_page_loses_only_what_stood_on_it() {
    let whole = TestArchive::new();
    let before = block_on(async {
        let archive = whole.open().await.unwrap();
        fill(&archive).await.unwrap();
        all_of(&archive).await.unwrap()
    });
    let pages = std::fs::read(whole.file()).unwrap().len() / PAGE;
    // As many at once as a machine usually can do.
    let next = AtomicUsize::new(1);
    let work = || {
        let numbers = std::iter::repeat_with(|| next.fetch_add(1, Ordering::Relaxed));
        let numbers = numbers.take_while(|number| *number <= pages);
        let outcomes = numbers.map(|number| block_on(without_the_page(number, &whole, &before)));
        outcomes.collect::<Vec<_>>()
    };
    let outcomes: Vec<Outcome> = std::thread::scope(|scope| {
        let threads: Vec<_> = (0..4).map(|_| scope.spawn(work)).collect();
        threads.into_iter().flat_map(|thread| thread.join().unwrap()).collect()
    });

    assert_eq!(outcomes.len(), pages);
    let unopened = outcomes.iter().filter(|page| !page.has_opened).count();
    assert!(unopened > 1, "without some pages nothing opens at all");
    for (thing, was) in &before {
        let expected = match thing {
            // From the index of the names, if need be.
            Thing::Conversation(_) => 0..=0,
            Thing::Setting(_) | Thing::Record(_) => 1..=1,
            // With its message as well, and the notes with either.
            Thing::File(_) => 1..=2,
            Thing::Notes(_) => 2..=3,
            Thing::Message(..) if was.len() < 1000 => 1..=1,
            Thing::Message(..) => 1..=5,
        };
        let times = outcomes.iter().filter(|page| page.lost.contains(thing)).count();
        assert!(expected.contains(&times), "{thing:?} is lost {times} times");
    }
}

/// A file that ends too early, and one that has lost many of its pages at
/// random: what is there afterwards was there before.
#[test]
fn whatever_is_lost_the_rest_is_as_it_was() {
    block_on(async {
        let whole = TestArchive::new();
        let archive = whole.open().await.unwrap();
        fill(&archive).await.unwrap();
        let before = all_of(&archive).await.unwrap();
        drop(archive);
        let file = std::fs::read(whole.file()).unwrap();
        let pages = file.len() / PAGE;
        for seed in 0..30 {
            let rng = SeededRng::new(seed);
            let below = |most: usize| usize::try_from(rng.next_u64() % most as u64).unwrap();
            let mut damaged = file.clone();
            let mut numbers: BTreeSet<_> = (0..1 + below(40)).map(|_| 1 + below(pages)).collect();
            if seed.is_multiple_of(4) {
                numbers.insert(1);
            }
            numbers.iter().for_each(|number| damage(&mut damaged, *number));
            let mut lost = numbers.len();
            if seed.is_multiple_of(3) {
                damaged.truncate(PAGE * pages / 2 + below(PAGE * pages / 2));
                let whole = damaged.len() / PAGE;
                lost = pages - whole + numbers.iter().filter(|number| **number <= whole).count();
            }
            let place = TestArchive::with_key_of(&whole).await;
            std::fs::write(place.file(), &damaged).unwrap();
            place.put_contents(&whole.contents());

            let when = format!("seed {seed}");
            let repaired = repair(&place).await.unwrap_or_else(|e| panic!("{when}: {e}"));
            let archive = place.open().await.unwrap_or_else(|e| panic!("{when}: {e}"));
            let after = all_of(&archive).await.unwrap_or_else(|e| panic!("{when}: {e}"));
            // Only the first page says how many there were.
            let is_told = !numbers.contains(&1);
            assert!(
                repaired.damaged_pages == lost as u64 || !is_told,
                "{when}: {lost} pages"
            );
            assert_nothing_new(&before, &after, &repaired, &when);
            assert!(after.len() > before.len() / 8, "{when}: {} are left", after.len());
            for lost in repaired.lost {
                if let Some(conversation) = lost.conversation {
                    let thing = Thing::Message(conversation, lost.id);
                    assert!(
                        before.contains_key(&thing) && !after.contains_key(&thing),
                        "{when}: {thing:?}"
                    );
                }
            }
        }
    });
}

/// The last commits stand in the log until that goes into the file. A page of
/// the file that the log has anew may be damaged.
#[test]
fn what_is_only_in_the_log_is_there() {
    block_on(async {
        let place = TestArchive::new();
        let archive = place.open().await.unwrap();
        fill(&archive).await.unwrap();
        archive.settle().await.unwrap();
        let mut rows: Vec<_> = (0..100)
            .map(|n| {
                Mutation::InsertMessage(message(
                    direct(1).as_str(),
                    &format!("late{n}"),
                    5000 + n,
                    "the last ones",
                ))
            })
            .collect();
        rows.push(Mutation::DeleteConversation(direct(2)));
        archive.commit(rows).await.unwrap();
        let before = all_of(&archive).await.unwrap();
        // The app is killed here.
        let killed = place.copy().await;
        let log = killed.files()["archive.db-wal"].clone();
        assert!(log.len() > 10 * PAGE);
        let repaired = repair(&killed).await.unwrap();
        assert_eq!((repaired.damaged_pages, repaired.lost), (0, Vec::new()));
        let mut again = all_of(&killed.open().await.unwrap()).await.unwrap();
        assert_eq!(again, before);

        // The pages that the log has: only they are damaged in the file.
        let killed = place.copy().await;
        let mut file = std::fs::read(killed.file()).unwrap();
        let in_log: BTreeSet<_> = log[32..]
            .chunks(24 + PAGE)
            .map(|frame| u32::from_be_bytes(frame[..4].try_into().unwrap()) as usize)
            .filter(|number| number * PAGE <= file.len())
            .collect();
        assert!(in_log.contains(&1) && in_log.len() > 5, "{in_log:?}");
        in_log.iter().for_each(|number| damage(&mut file, *number));
        std::fs::write(killed.file(), &file).unwrap();
        assert_eq!(repair(&killed).await.unwrap().damaged_pages, 0);
        again = all_of(&killed.open().await.unwrap()).await.unwrap();
        assert_eq!(again, before);

        // A commit that did not get into the log as a whole never happened, nor
        // one of which something is damaged there: SQLite sees it so, too.
        let mut damaged = log.clone();
        damaged[log.len() / 2] ^= 1;
        for log in [&log[..log.len() - 1], &damaged] {
            let (killed, other) = (place.copy().await, place.copy().await);
            for place in [&killed, &other] {
                std::fs::write(place.dir().join("archive.db-wal"), log).unwrap();
            }
            assert_eq!(repair(&killed).await.unwrap().damaged_pages, 0);
            let found = all_of(&killed.open().await.unwrap()).await.unwrap();
            assert_ne!(found, before);
            assert_eq!(found, all_of(&other.open().await.unwrap()).await.unwrap());
        }
    });
}

/// The first bytes of the file are neither encrypted nor checked: they are
/// always the same, and written anew.
#[test]
fn a_changed_start_costs_nothing() {
    block_on(async {
        let place = TestArchive::new();
        let archive = place.open().await.unwrap();
        fill(&archive).await.unwrap();
        let before = all_of(&archive).await.unwrap();
        drop(archive);
        let mut file = std::fs::read(place.file()).unwrap();
        file[20] ^= 1;
        std::fs::write(place.file(), &file).unwrap();
        assert_eq!(place.open().await.err().unwrap().code, codes::UNREADABLE);
        let repaired = repair(&place).await.unwrap();
        assert_eq!((repaired.damaged_pages, &repaired.lost[..]), (0, &[][..]));
        assert!(!repaired.is_state_lost && !repaired.are_settings_lost);
        assert_eq!(all_of(&place.open().await.unwrap()).await.unwrap(), before);

        // They also say how long the file was. Another page knows whether it
        // was longer.
        let mut file = std::fs::read(place.file()).unwrap();
        file[24..32].fill(0);
        for is_cut_off in [false, true] {
            let place = TestArchive::with_key_of(&place).await;
            let end = file.len() - if is_cut_off { PAGE } else { 0 };
            std::fs::write(place.file(), &file[..end]).unwrap();
            let repaired = repair(&place).await.unwrap();
            assert_eq!(
                (repaired.is_state_lost, repaired.are_settings_lost),
                (is_cut_off, is_cut_off)
            );
            let is_there = all_of(&place.open().await.unwrap()).await.unwrap() == before;
            assert!(is_there || is_cut_off);
        }
    });
}

/// Until the new file is complete, the damaged one is there; from then on the
/// new one is.
#[test]
fn the_app_may_end_at_any_moment() {
    block_on(async {
        let place = TestArchive::new();
        let archive = place.open().await.unwrap();
        fill(&archive).await.unwrap();
        let killed = place.copy().await;
        assert!(killed.files().contains_key("archive.db-wal"));
        let before = all_of(&archive).await.unwrap();
        drop(archive);

        // While it is written.
        for end in ["", "-wal", "-shm", "-journal"] {
            std::fs::write(killed.dir().join(format!("archive.db.new{end}")), "half").unwrap();
        }
        assert_eq!(all_of(&killed.open().await.unwrap()).await.unwrap(), before);
        let names: Vec<_> = killed.files().into_keys().collect();
        assert_eq!(names, ["archive.db"]);

        // Once it is complete: the log of the damaged one does not go into it.
        let killed = place.copy().await;
        let other = place.copy().await;
        let mut file = std::fs::read(other.file()).unwrap();
        (3..30).for_each(|number| damage(&mut file, number));
        std::fs::write(other.file(), &file).unwrap();
        repair(&other).await.unwrap();
        let after = all_of(&other.open().await.unwrap()).await.unwrap();
        assert_ne!(after, before);
        std::fs::copy(other.file(), killed.dir().join("archive.db.repaired")).unwrap();
        std::fs::write(
            killed.dir().join("archive.db-wal"),
            &place.copy().await.files()["archive.db"][..100],
        )
        .unwrap();
        assert_eq!(all_of(&killed.open().await.unwrap()).await.unwrap(), after);
        let names: Vec<_> = killed.files().into_keys().collect();
        assert_eq!(names, ["archive.db"]);
    });
}

/// Nothing changes when it cannot be repaired.
#[test]
fn an_archive_that_nobody_can_repair_stays_as_it_is() {
    block_on(async {
        let place = TestArchive::new();
        let code = async |place: &TestArchive| repair(place).await.unwrap_err().code;
        assert_eq!(repair(&place).await.unwrap_err().kind, ErrorKind::NotFound);
        let archive = place.open().await.unwrap();
        fill(&archive).await.unwrap();
        assert_eq!(code(&place).await, codes::BUSY, "it is open");
        drop(archive);
        let files = place.files();

        // With another key every page looks damaged.
        let key = place.keys.get(TestArchive::KEY).await.unwrap().unwrap();
        let mut other = key.expose().to_vec();
        other[0] ^= 1;
        place.keys.put(TestArchive::KEY, SecretBytes::new(other)).await.unwrap();
        assert_eq!(code(&place).await, codes::UNREADABLE);
        assert!(place.files() == files, "the files are as they were");
        place.keys.delete(TestArchive::KEY).await.unwrap();
        assert_eq!(code(&place).await, codes::KEY_MISSING);
        assert!(place.files() == files, "the files are as they were");

        // Whoever does not wait for it any more has the archive back soon.
        place.keys.put(TestArchive::KEY, key).await.unwrap();
        let config = place.config();
        let mut repairs = Box::pin(SqlArchive::repair(&config, &place.keys, |_, _| Ok(()), |_| Vec::new()));
        assert!(futures::poll!(repairs.as_mut()).is_pending());
        drop(repairs);
        let archive = loop {
            match place.open().await {
                Err(e) if e.code == codes::BUSY => std::thread::sleep(std::time::Duration::from_millis(1)),
                archive => break archive.unwrap(),
            }
        };
        assert_eq!(archive.conversations().await.unwrap().len(), 40);
    });
}

/// How far it is.
#[test]
fn it_says_how_far_it_is() {
    block_on(async {
        let place = TestArchive::new();
        let archive = place.open().await.unwrap();
        let mut rows = vec![Mutation::PutConversation(row_of(&direct(0), 0))];
        let long = "x".repeat(3000);
        let text = |n: i64| MessageRecord {
            event_id: None,
            ..message(direct(0).as_str(), &format!("m{n}"), n, &long)
        };
        rows.extend((0..1500).map(|n| Mutation::InsertMessage(text(n))));
        archive.commit(rows).await.unwrap();
        drop(archive);
        let (tell, told) = std::sync::mpsc::channel();
        let progress = move |done, all| {
            tell.send((done, all)).unwrap();
            Ok(())
        };
        let repaired = SqlArchive::repair(&place.config(), &place.keys, progress, |_| Vec::new())
            .await
            .unwrap();
        assert_eq!((repaired.messages, repaired.damaged_pages), (1500, 0));
        let told: Vec<_> = told.iter().collect();
        let all = told[0].1;
        assert!(told.len() >= 3 && told.is_sorted(), "{told:?}");
        assert!(told.iter().all(|said| said.1 == all) && told.last() == Some(&(all, all)));
    });
}

/// What the caller wants to remember of it is in the new archive, which can be
/// all that is left of a repair: the app may end before it hears of it.
#[test]
fn the_new_archive_says_what_happened() {
    block_on(async {
        let place = TestArchive::new();
        let archive = place.open().await.unwrap();
        fill(&archive).await.unwrap();
        let earlier = Mutation::SetSetting {
            key: "device.repair".to_owned(),
            value: Some(json!("an earlier one")),
        };
        archive.commit(vec![earlier]).await.unwrap();
        drop(archive);
        let note = |repaired: &Repaired| vec![("device.repair".to_owned(), json!(repaired.messages))];
        let repaired = SqlArchive::repair(&place.config(), &place.keys, |_, _| Ok(()), note).await;
        let archive = place.open().await.unwrap();
        let said = archive.setting("device.repair").await.unwrap();
        assert_eq!(said, Some(json!(repaired.unwrap().messages)));
    });
}
