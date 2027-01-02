// SPDX-License-Identifier: AGPL-3.0-only

//! An account moves to another phone in a backup, as
//! [`Export`] writes it and [`Import`] takes it.

use std::sync::{Mutex, MutexGuard, PoisonError};

use futures::{StreamExt, TryStreamExt, stream};
use usir_testkit::archive::MemoryArchive;
use usir_types::archive::{
    ArchiveRow, ConversationKind, ConversationRecord, ImportSource, Marks, MessageRecord, ModuleImport, ModuleImported,
};
use usir_types::crypto::PrivateKeys;
use usir_types::matrix::{CreateRoom, KeyRule, TimelineGap};
use usir_types::secret_store::codes as store_codes;
use usir_types::{ConversationId, MessageId};
use zeroize::Zeroizing;

use super::super::backup::KeysTaken;
use super::recovering::{PASSWORD, alices_phone};
use super::*;
use crate::account_id;
use crate::backup::body::{BackupReader, BackupSecrets, BackupWriter, Entry, Front, JsonObject, LineKind};
use crate::backup::codes as backup_codes;
use crate::backup::export::{Export, Exported};
use crate::backup::file::{HEADER_BYTES, Header};
use crate::backup::import::{Check, Import, Imported};
use crate::backup::origin::Origin;
use crate::password::{KdfParams, Password};

pub(super) type Old<'a> = Phone<'a, RealIdentityHarness>;

/// Records of one module, by their keys.
type Records = Vec<(String, Vec<u8>)>;

pub(super) fn lock<T>(of: &Mutex<T>) -> MutexGuard<'_, T> {
    of.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The module of the direct chats: it keeps what it is given, and notes it.
pub(super) struct Chats {
    archive: Arc<dyn Archive>,
    given: Mutex<Vec<ArchiveRow>>,
    from: Mutex<Option<ImportSource>>,
    /// The records of contacts that were there with the first conversation.
    contacts: Mutex<Option<Records>>,
}

impl Chats {
    pub(super) fn new(archive: &Arc<dyn Archive>) -> Arc<Self> {
        Arc::new(Self {
            archive: archive.clone(),
            given: Mutex::default(),
            from: Mutex::default(),
            contacts: Mutex::default(),
        })
    }

    fn given(&self) -> Vec<ArchiveRow> {
        lock(&self.given).clone()
    }

    /// Where the rows came from, once there were any.
    pub(super) fn source(&self) -> Option<ImportSource> {
        *lock(&self.from)
    }
}

#[async_trait]
impl ModuleImport for Chats {
    async fn import(&self, rows: Vec<ArchiveRow>, from: ImportSource) -> Result<ModuleImported> {
        assert!(rows.iter().all(ArchiveRow::is_carried));
        *lock(&self.from) = Some(from);
        if rows.iter().any(|row| matches!(row, ArchiveRow::Conversation(_))) {
            let contacts = self.archive.records(MODULE, "").await?;
            lock(&self.contacts).get_or_insert(contacts);
        }
        lock(&self.given).extend(rows.iter().cloned());
        let waits = |row: &&ArchiveRow| matches!(row, ArchiveRow::Record { key, .. } if key.starts_with("out/"));
        let unsent = rows.iter().filter(waits).count() as u64;
        let skipped = self.archive.import(rows).await?.skipped;
        Ok(ModuleImported { skipped, unsent })
    }
}

pub(super) fn conversation(id: &str, kind: ConversationKind, data: Json) -> Mutation {
    Mutation::PutConversation(ConversationRecord {
        id: ConversationId::new(id),
        kind,
        room_id: None,
        last_activity: Timestamp::from_millis(START),
        data,
    })
}

pub(super) fn message(conversation: &str, n: i64) -> Mutation {
    Mutation::PutMessage(MessageRecord {
        conversation: ConversationId::new(conversation),
        id: MessageId::new(format!("{n:06}")),
        sender: UserId::new("@ubobaaaaaaaaaaaaaa:hs1.usir.test"),
        timestamp: Timestamp::from_millis(START + n),
        event_id: None,
        content: json!({ "msgtype": "m.text", "body": format!("message {n}") }),
    })
}

/// The place before the messages of a channel, where older ones are missing.
fn gap(conversation: &str) -> Mutation {
    let Mutation::PutMessage(mut gap) = message(conversation, -1) else {
        unreachable!("a message");
    };
    gap.content = json!({});
    let missing = Marks {
        gap: Some(TimelineGap::new("older")),
        ..Marks::default()
    };
    assert!(gap.set_marks(&missing));
    Mutation::PutMessage(gap)
}

pub(super) fn record(module: &str, key: &str) -> Mutation {
    Mutation::SetRecord {
        module: module.to_owned(),
        key: key.to_owned(),
        value: Some(format!("{module} {key}").into_bytes()),
    }
}

/// What the modules on the old phone keep: 700 messages in two
/// conversations, and one conversation without. The channels have older ones
/// that did not come yet.
pub(super) async fn fill(archive: &dyn Archive) {
    let mut mutations = vec![
        Mutation::SetSetting {
            key: "privacy.never_use_server".to_owned(),
            value: Some(json!(true)),
        },
        record(
            "community",
            "person/!space:hs1.usir.test/@ubobaaaaaaaaaaaaaa:hs1.usir.test",
        ),
        record("community", "report/01"),
        record("community", "space/!space:hs1.usir.test"),
        record("dm", "known/@ubobaaaaaaaaaaaaaa:hs1.usir.test"),
        record("dm", "out/1"),
        conversation(
            "a-channel",
            ConversationKind::Channel,
            json!({ "space": "!space:hs1.usir.test" }),
        ),
        conversation("b-empty", ConversationKind::Channel, json!({})),
        conversation(
            "c-chat",
            ConversationKind::Direct,
            json!({ "peer": "@ubobaaaaaaaaaaaaaa:hs1.usir.test" }),
        ),
        Mutation::SetUnread {
            conversation: ConversationId::new("c-chat"),
            count: 3,
        },
    ];
    mutations.extend(["a-channel", "b-empty"].map(gap));
    mutations.extend((0..100).map(|n| message("a-channel", n)));
    mutations.extend((0..600).map(|n| message("c-chat", n)));
    archive.commit(mutations).await.unwrap();
}

/// Everything in `archive` that a backup takes along.
pub(super) async fn rows(archive: &dyn Archive) -> Vec<ArchiveRow> {
    archive.export(None, usize::MAX).await.unwrap()
}

pub(super) fn is_of_contacts(row: &ArchiveRow) -> bool {
    matches!(row, ArchiveRow::Record { module, .. } if module == MODULE)
}

/// A room of the account with a message in it, so that the phone has a room
/// key.
pub(super) async fn send(phone: &Old<'_>) {
    let room = phone.client.create_room(CreateRoom::default()).await.unwrap();
    phone.client.sync_once(Duration::ZERO).await.unwrap();
    let rule = KeyRule::Community { space: room.clone() };
    phone.client.set_key_rule(&room, rule).await.unwrap();
    let text = json!({ "msgtype": "m.text", "body": "hello" });
    phone.client.send_message(&room, "m.room.message", text).await.unwrap();
}

pub(super) async fn room_keys(identity: &DeviceIdentity) -> Vec<Json> {
    let room_keys = identity.crypto.export_room_keys().await.unwrap();
    room_keys.try_collect().await.unwrap()
}

/// The backup that `writer` begins, of everything on the phone of
/// `identity`.
pub(super) async fn written(identity: &DeviceIdentity, writer: BackupWriter) -> (Vec<u8>, Exported) {
    let room_keys = identity.crypto.export_room_keys().await.unwrap();
    let mut export = Export::new(writer, Some(room_keys), identity.archive.clone());
    let mut bytes = Vec::new();
    while let Some(next) = export.next().await.unwrap() {
        bytes.extend_from_slice(&next);
    }
    (bytes, export.exported())
}

/// The backup of the account on `phone`, as the old phone sends it face to
/// face.
pub(super) async fn backup_of(phone: &Old<'_>) -> Vec<u8> {
    let front = phone.identity.backup_front(&phone.user_id()).await.unwrap();
    written(&phone.identity, BackupWriter::to_body(&front)).await.0
}

/// What a backup begins with.
pub(super) fn front_of(body: &[u8]) -> Front {
    let mut reader = BackupReader::from_body();
    reader.push(body);
    reader.end();
    match reader.next_entry().unwrap() {
        Some(Entry::Front(front)) => *front,
        other => panic!("not the front: {other:?}"),
    }
}

/// `user` on another phone, logged in, with nothing else on it.
pub(super) async fn next_phone(
    setup: &Setup<'_, RealIdentityHarness>,
    user: &UserId,
    seed: u64,
) -> Arc<DeviceIdentity> {
    let phone = setup.phone(seed);
    phone.log_in(&setup.server, user).await;
    Arc::new(restarted(&phone.identity))
}

/// The same, with the key identity from the backup `body`, as somebody logs
/// in who has nothing else.
pub(super) async fn restored(setup: &Setup<'_, RealIdentityHarness>, body: &[u8], seed: u64) -> Arc<DeviceIdentity> {
    let phone = setup.phone(seed);
    let front = front_of(body);
    let own = phone.identity.restore_from_backup(&front).await.unwrap();
    assert_eq!(own.user_id, front.user_id);
    phone.log_in(&setup.server, &own.user_id).await;
    Arc::new(restarted(&phone.identity))
}

pub(super) fn importing(identity: &Arc<DeviceIdentity>, chats: &Arc<Chats>, origin: Origin) -> Import {
    let reader = BackupReader::from_body();
    Import::into_account(
        reader,
        identity.clone(),
        chats.clone(),
        ImportSource::OldPhone,
        origin,
        false,
    )
}

/// Takes the whole backup `body`, which comes in pieces.
pub(super) async fn take(identity: &Arc<DeviceIdentity>, body: &[u8], origin: Origin) -> Result<Imported> {
    let mut import = importing(identity, &Chats::new(&identity.archive), origin);
    for piece in body.chunks(1000) {
        assert!(import.push(piece).await?, "nothing is wrong with it");
    }
    import.end().await
}

pub(super) async fn private_keys(identity: &DeviceIdentity) -> PrivateKeys {
    identity.crypto.export_private_keys().await.unwrap()
}

/// The old phone of a key identity, with everything that a backup can have:
/// a key backup, a record key, contacts, rows of every module and a room
/// key. The contacts were verified in person, confirmed, only seen, and
/// scanned with a code that did not fit.
pub(super) async fn old_phone<'a>(setup: &Setup<'a, RealIdentityHarness>, seed: u64) -> (Old<'a>, Vec<UserId>) {
    let alice = setup.key_account(seed).await;
    let recovery = alice.identity.recovery_secret().await.unwrap();
    alice.client.reset_key_backup(&recovery).await.unwrap();
    alice.identity.set_up_record_key(None).await.unwrap();
    let bob = setup.key_account(seed + 1).await;
    let carol = setup.regular_account("carol", seed + 2).await;
    let dave = setup.key_account(seed + 3).await;
    let scanned = bob.scan().await;
    alice.identity.verify_in_person(&bob.user_id(), &scanned).await.unwrap();
    let check = alice.check(&carol.user_id()).await;
    alice.confirm(&check).await;
    alice.check(&dave.user_id()).await;
    let erin = setup.regular_account("erin", seed + 4).await;
    let another = ScannedIdentity {
        master_key: setup.master_key("another"),
        current_key: None,
    };
    does_not_fit(&alice, &erin.user_id(), &another).await;
    fill(&*alice.identity.archive).await;
    send(&alice).await;
    let contacts = [&bob, &carol, &dave, &erin].map(Phone::user_id);
    (alice, contacts.to_vec())
}

pub(super) const ALL: Imported = Imported {
    conversations: 2,
    messages: 700,
    room_keys: 1,
    files: 0,
    left_out: 0,
    needs_update: false,
    unsent: 1,
    damaged: false,
};

/// The new phone of a key identity has nothing but the backup: it logs in
/// with the seed in it, and then it is as the old one was.
#[test]
fn a_key_identity_moves_to_a_new_phone() {
    let harness = RealIdentityHarness::new();
    let setup = Setup::new(&harness);
    block_on(async {
        let (alice, contacts) = old_phone(&setup, 600).await;
        let front = alice.identity.backup_front(&alice.user_id()).await.unwrap();
        let (body, exported) = written(&alice.identity, BackupWriter::to_body(&front)).await;
        assert_eq!(
            exported,
            Exported {
                conversations: 2,
                messages: 700,
                room_keys: 1,
                ..Exported::default()
            }
        );

        let new = restored(&setup, &body, 610).await;
        assert_eq!(
            new.own_key_identity().await.unwrap(),
            alice.identity.own_key_identity().await.unwrap()
        );
        assert_eq!(new.check_own_declaration().await.unwrap(), OwnDeclaration::NotHeld);
        let origin = new.backup_origin(&front_of(&body)).await.unwrap();
        assert_eq!(origin, Origin::Own);
        let mut events = new.subscribe();
        assert_eq!(take(&new, &body, origin).await.unwrap(), ALL);

        // The private keys and the record key, which the new phone needs
        // no network for now.
        assert_eq!(private_keys(&new).await, private_keys(&alice.identity).await);
        assert!(private_keys(&new).await.key_backup.is_some());
        assert_eq!(new.check_own_declaration().await.unwrap(), OwnDeclaration::Published);
        assert_eq!(drain(&mut events), [IdentityEvent::RecordKeyChanged]);
        harness.keys(&new).fail(Some(client_codes::NETWORK));
        assert_eq!(sealed_with(&new).await, sealed_with(&alice.identity).await);
        harness.keys(&new).fail(None);
        assert_eq!(room_keys(&new).await, room_keys(&alice.identity).await);

        // Everything of the modules, and what the old phone knew of the
        // contacts.
        let mut there = rows(&*new.archive).await;
        let mut old = rows(&*alice.identity.archive).await;
        there.retain(|row| !is_of_contacts(row));
        old.retain(|row| !is_of_contacts(row));
        assert_eq!(there, old);
        for contact in &contacts {
            assert_eq!(new.last_check(contact).await.unwrap(), None);
            let check = new.check_contact(contact).await.unwrap();
            assert_eq!(check, alice.check(contact).await);
        }
        let [bob, carol, dave, erin] = &contacts[..] else {
            unreachable!()
        };
        assert!(new.check_contact(bob).await.unwrap().verified_in_person);
        assert!(new.check_contact(carol).await.unwrap().accepted.is_some());
        assert_eq!(
            new.check_contact(dave).await.unwrap().verdict(),
            IdentityVerdict::NoObjection
        );
        assert!(new.check_contact(erin).await.unwrap().not_as_scanned);

        // Once more, and on the phone that wrote it: nothing changes.
        for phone in [new, Arc::new(restarted(&alice.identity))] {
            let before = (rows(&*phone.archive).await, private_keys(&phone).await);
            let mut events = phone.subscribe();
            assert_eq!(take(&phone, &body, Origin::Own).await.unwrap(), ALL);
            assert_eq!((rows(&*phone.archive).await, private_keys(&phone).await), before);
            assert_eq!(drain(&mut events), []);
        }
    });
}

/// A regular account logs in as usual; the backup then has what only its
/// old phone had.
#[test]
fn a_regular_account_moves_to_a_new_phone() {
    let harness = RealIdentityHarness::new();
    let setup = Setup::new(&harness);
    block_on(async {
        let alice = setup.regular_account("alice", 620).await;
        let recovery = passphrase("correct horse battery staple");
        alice.client.enable_recovery(&recovery).await.unwrap();
        alice.identity.set_up_record_key(Some(&recovery)).await.unwrap();
        fill(&*alice.identity.archive).await;
        send(&alice).await;
        let body = backup_of(&alice).await;
        assert!(front_of(&body).identity.is_none());

        let new = next_phone(&setup, &alice.user_id(), 621).await;
        let refused = new.restore_from_backup(&front_of(&body)).await.unwrap_err();
        assert_eq!(code(refused), (ErrorKind::NotFound, backup_codes::NO_KEY.into()));
        let origin = new.backup_origin(&front_of(&body)).await.unwrap();
        assert_eq!(origin, Origin::Own);
        assert_eq!(take(&new, &body, origin).await.unwrap(), ALL);
        assert_eq!(private_keys(&new).await, private_keys(&alice.identity).await);
        assert_eq!(sealed_with(&new).await, sealed_with(&alice.identity).await);
        assert_eq!(rows(&*new.archive).await, rows(&*alice.identity.archive).await);
        // It knows its own identity now, also offline.
        assert_eq!(new.backup_origin(&front_of(&body)).await.unwrap(), Origin::Own);
    });
}

/// A phone that has the identity asks the user for nothing any more, who may
/// not import the backup once more then. So it has the record key as soon as
/// it has the identity, and says that it waits for it until then.
#[test]
fn the_record_key_of_a_backup_comes_with_the_identity() {
    let harness = RealIdentityHarness::new();
    let setup = Setup::new(&harness);
    block_on(async {
        let alice = alices_phone(&setup, 760).await;
        alice.identity.set_recovery(PASSWORD).await.unwrap();
        let user = alice.user_id();
        let front = front_of(&backup_of(&alice).await);
        let the_same = sealed_with(&alice.identity).await;
        for (seed, (heard, is_closed)) in [(false, false), (false, true), (true, false), (true, true)]
            .into_iter()
            .enumerate()
        {
            let what = format!("heard: {heard}, closed: {is_closed}");
            let mut new = next_phone(&setup, &user, 761 + seed as u64).await;
            harness.network.break_at("import_private_keys", heard);
            assert!(new.import_keys(&front).await.unwrap_err().is_retryable(), "{what}");
            if is_closed {
                new = Arc::new(restarted(&new));
            }
            assert_eq!(new.crypto.held_master_key().await.unwrap().is_some(), heard, "{what}");
            if heard {
                assert_eq!(sealed_with(&new).await, the_same, "{what}");
            } else {
                assert_eq!(cannot_seal(&new).await, waits(), "{what}");
            }
            // The user may do it all the same.
            assert_eq!(new.import_keys(&front).await.unwrap(), KeysTaken::All, "{what}");
            assert_eq!(sealed_with(&new).await, the_same, "{what}");
            assert!(new.offered(&user).await.unwrap().is_empty(), "{what}");
        }

        // The phone of a key identity gets it with its seed, so nothing waits.
        let (keys, _) = old_phone(&setup, 770).await;
        let body = backup_of(&keys).await;
        let new = restored(&setup, &body, 771).await;
        harness.network.break_at("import_private_keys", false);
        assert!(new.import_keys(&front_of(&body)).await.unwrap_err().is_retryable());
        assert!(new.offered(&keys.user_id()).await.unwrap().is_empty());
    });
}

/// The rows of the direct chats go through their module, and nothing else
/// does: every record before every conversation, and what is remembered
/// about the contacts before that.
#[test]
fn the_direct_chats_take_their_own_rows() {
    let harness = RealIdentityHarness::new();
    let setup = Setup::new(&harness);
    block_on(async {
        let (alice, _) = old_phone(&setup, 630).await;
        let body = backup_of(&alice).await;
        let new = restored(&setup, &body, 640).await;
        let chats = Chats::new(&new.archive);
        let mut import = importing(&new, &chats, Origin::Own);
        import.push(&body).await.unwrap();
        import.end().await.unwrap();
        let is_chat = |row: &ArchiveRow| match row {
            ArchiveRow::Record { module, .. } => module == "dm",
            ArchiveRow::Conversation(record) => record.kind == ConversationKind::Direct,
            _ => false,
        };
        let mut chats_rows = rows(&*alice.identity.archive).await;
        chats_rows.retain(is_chat);
        assert_eq!(chats.given(), chats_rows);
        assert_eq!(chats_rows.len(), 3);
        assert_eq!(chats.source(), Some(ImportSource::OldPhone));
        let contacts = new.archive.records(MODULE, "").await.unwrap();
        assert_eq!(*lock(&chats.contacts), Some(contacts));
    });
}

/// The phone reads its room keys part by part, and can fail at each.
#[test]
fn an_export_goes_on_after_room_keys_that_could_not_be_read() {
    let harness = RealIdentityHarness::new();
    let setup = Setup::new(&harness);
    block_on(async {
        let (alice, _) = old_phone(&setup, 1280).await;
        send(&alice).await;
        let all = room_keys(&alice.identity).await;
        assert!(!all.is_empty());
        let failing = all.iter().flat_map(|key| {
            let error = UsirError::internal("read the room keys");
            [Err(error), Ok(key.clone())]
        });
        let failing = stream::iter(failing.collect::<Vec<_>>()).boxed();
        let front = alice.identity.backup_front(&alice.user_id()).await.unwrap();
        let writer = BackupWriter::to_body(&front);
        let mut export = Export::new(writer, Some(failing), alice.identity.archive.clone());
        let (mut body, mut failures) = (Vec::new(), 0);
        loop {
            match export.next().await {
                Ok(Some(next)) => body.extend_from_slice(&next),
                Ok(None) => break,
                Err(_) => failures += 1,
            }
        }
        assert_eq!((failures, export.exported().room_keys), (all.len(), all.len() as u64));
        let without_failures = written(&alice.identity, BackupWriter::to_body(&front)).await;
        assert_eq!((body, export.exported()), without_failures);
    });
}

/// Stopped at any point and started again, an import ends as one that went
/// through.
#[test]
fn an_import_can_stop_at_any_point() {
    let harness = RealIdentityHarness::new();
    let setup = Setup::new(&harness);
    block_on(async {
        let (alice, _) = old_phone(&setup, 650).await;
        let body = backup_of(&alice).await;
        let whole = restored(&setup, &body, 660).await;
        assert_eq!(take(&whole, &body, Origin::Own).await.unwrap(), ALL);
        for part in 1..8 {
            let new = restored(&setup, &body, 660 + part).await;
            let mut import = importing(&new, &Chats::new(&new.archive), Origin::Own);
            assert!(import.push(&body[..body.len() * part as usize / 8]).await.unwrap());
            drop(import);
            assert_eq!(take(&new, &body, Origin::Own).await.unwrap(), ALL);
            assert_eq!(rows(&*new.archive).await, rows(&*whole.archive).await);
            assert_eq!(private_keys(&new).await, private_keys(&whole).await);
        }
    });
}

/// Whoever had the seed before a rotation can write a backup too. The user
/// may take the messages from one, and nothing that says whom to trust or
/// where messages go.
#[test]
fn a_backup_from_before_a_rotation_brings_only_messages() {
    let harness = RealIdentityHarness::new();
    let setup = Setup::new(&harness);
    block_on(async {
        let (alice, contacts) = old_phone(&setup, 670).await;
        // Where nothing can say that it is from an old backup, it stays away.
        let mut text = message("a-channel", 1_000);
        if let Mutation::PutMessage(message) = &mut text {
            message.content = json!("only a text");
        }
        alice.identity.archive.commit(vec![text]).await.unwrap();
        let body = backup_of(&alice).await;
        setup.rotate(&alice).await;
        let new = setup.on_a_new_phone(&alice, 680).await;
        setup.recover_from(&alice, &new).await;
        let new = Arc::new(restarted(&new.identity));
        let keys = private_keys(&new).await;
        assert_eq!(
            new.backup_origin(&front_of(&body)).await.unwrap(),
            Origin::BeforeRotation
        );
        // Not as the user's own, whatever the app was told before.
        let refused = take(&new, &body, Origin::Own).await.unwrap_err();
        assert_eq!(code(refused), (ErrorKind::Forbidden, backup_codes::NOT_OWN.into()));
        assert_eq!(rows(&*new.archive).await, []);

        let chats = Chats::new(&new.archive);
        let mut import = importing(&new, &chats, Origin::BeforeRotation);
        import.push(&body).await.unwrap();
        let expected = Imported {
            unsent: 0,
            left_out: 1,
            ..ALL
        };
        assert_eq!(import.end().await.unwrap(), expected);
        assert_eq!(chats.given(), []);
        assert_eq!(private_keys(&new).await, keys);
        assert_eq!(harness.keys(&new).imports.load(Ordering::Relaxed), 0, "not even tried");
        for contact in &contacts {
            let nothing = Contact::new(contact.clone());
            let signer = new.signer().await.unwrap();
            assert_eq!(new.contact(contact).await.unwrap(), Contact { signer, ..nothing });
        }
        let mut expected = rows(&*alice.identity.archive).await;
        expected.retain(|row| match row {
            ArchiveRow::Setting { .. } | ArchiveRow::Record { .. } => false,
            ArchiveRow::Message(message) => message.content.is_object(),
            _ => true,
        });
        for row in &mut expected {
            match row {
                ArchiveRow::Conversation(record) => record.data = json!({}),
                ArchiveRow::Message(message) => assert!(message.mark_from_old_backup()),
                _ => {}
            }
        }
        assert_eq!(rows(&*new.archive).await, expected);
        assert_eq!(room_keys(&new).await.len(), 1);
    });
}

/// A device that still has the identity from before a reset keeps what the
/// reset left of it, and takes the rest of its own older backup. One that
/// has the new identity can no longer tell that the backup is the user's.
#[test]
fn a_backup_from_before_a_reset() {
    let harness = RealIdentityHarness::new();
    let setup = Setup::new(&harness);
    block_on(async {
        let alice = setup.regular_account("alice", 690).await;
        let bob = setup.key_account(691).await;
        let check = alice.check(&bob.user_id()).await;
        alice.confirm(&check).await;
        let body = backup_of(&alice).await;
        let other = setup.server.replace_identity(&alice.user_id()).unwrap();
        let other = setup.phone_of(other, 692);
        let old = Arc::new(restarted(&alice.identity));
        assert_eq!(old.backup_origin(&front_of(&body)).await.unwrap(), Origin::Own);
        take(&old, &body, Origin::Own).await.unwrap();
        assert_eq!(private_keys(&old).await, PrivateKeys::default());
        assert_eq!(
            other.identity.backup_origin(&front_of(&body)).await.unwrap(),
            Origin::Unknown
        );
    });
}

/// A phone restored from the 12 words alone has to reset cross-signing. The
/// private keys in the backup are of no use then, but its key of the key
/// backup is still the account's.
#[test]
fn the_key_of_the_key_backup_comes_after_a_reset() {
    let harness = RealIdentityHarness::new();
    let setup = Setup::new(&harness);
    block_on(async {
        let (alice, _) = old_phone(&setup, 695).await;
        let body = backup_of(&alice).await;
        let old = private_keys(&alice.identity).await;
        let new = setup.reset_on_new_device(&alice, 699).await;
        let new = Arc::new(restarted(&new.identity));
        let before = private_keys(&new).await;
        assert!(before.cross_signing.is_some() && before.cross_signing != old.cross_signing);
        assert_eq!(before.key_backup, None);
        let origin = new.backup_origin(&front_of(&body)).await.unwrap();
        assert_eq!(origin, Origin::Own, "by the seed");
        assert_eq!(take(&new, &body, origin).await.unwrap(), ALL);
        let after = private_keys(&new).await;
        assert_eq!(after.cross_signing, before.cross_signing);
        assert_eq!(after.key_backup, old.key_backup);
        // The record key of the old identity is not one that this phone uses.
        assert_eq!(new.record_key_for_backup().await.unwrap(), None);
    });
}

/// What the archive of an account that is not logged in here has can be
/// backed up as well. Private keys are only those of the account itself.
#[test]
fn a_backup_has_only_the_keys_of_its_account() {
    let harness = RealIdentityHarness::new();
    let setup = Setup::new(&harness);
    block_on(async {
        let (alice, _) = old_phone(&setup, 745).await;
        let front = alice.identity.backup_front(&alice.user_id()).await.unwrap();
        assert!(front.identity.is_some() && front.secrets.master.is_some() && front.secrets.record_key.is_some());
        let with_a_key = setup.key_account(749).await.user_id();
        for mallory in [UserId::new(regular("mallory")), with_a_key] {
            let front = alice.identity.backup_front(&mallory).await.unwrap();
            assert_eq!(front.user_id, mallory);
            assert!(front.identity.is_none());
            assert_eq!(front.secrets, BackupSecrets::default());
        }
        // Logged out, it still has the seed.
        let phone = setup.phone(748);
        harness.copy_key_identity(&alice.identity, &phone.identity).await;
        let front = phone.identity.backup_front(&alice.user_id()).await.unwrap();
        assert!(front.identity.is_some());
        assert_eq!(front.secrets, BackupSecrets::default());
    });
}

/// Without a login nothing of an account works but its archive and the secure
/// storage, and a backup begins with what these two have.
#[test]
fn a_backup_without_a_login_has_the_seed_and_no_private_keys() {
    let harness = RealIdentityHarness::new();
    let setup = Setup::new(&harness);
    block_on(async {
        let (alice, _) = old_phone(&setup, 742).await;
        let identity = &alice.identity;
        let kept = async |user: UserId| {
            let now = harness.clock.now();
            kept_front(&user, &*identity.secrets, &*identity.archive, now).await
        };
        let whole = identity.backup_front(&alice.user_id()).await.unwrap();
        assert!(whole.identity.as_ref().is_some_and(|own| own.declaration.is_some()));
        let front = kept(alice.user_id()).await.unwrap();
        let without_secrets = Front {
            secrets: BackupSecrets::default(),
            ..whole
        };
        assert_eq!(front, without_secrets);
        // That is enough to log in with, and to have it all.
        let new = next_phone(&setup, &alice.user_id(), 744).await;
        new.restore_from_backup(&front).await.unwrap();
        assert_eq!(new.backup_origin(&front).await.unwrap(), Origin::Own);

        // For another account than that of the key it is as if there were
        // none, whatever is wrong with the key.
        let others = [regular("mallory"), setup.key_account(741).await.user_id().into_string()].map(UserId::new);
        for user in &others {
            let front = kept(user.clone()).await.unwrap();
            assert_eq!((&front.user_id, front.identity), (user, None));
        }
        harness.set_phone_locked(identity, true);
        assert_eq!(kept(alice.user_id()).await.unwrap_err().code, store_codes::LOCKED);
        assert!(kept(others[0].clone()).await.is_ok());
        harness.set_phone_locked(identity, false);
        harness.lose_seed(identity);
        assert_eq!(kept(alice.user_id()).await.unwrap().identity, None);
    });
}

/// A contact that changed before the new phone looked first: with what the
/// backup remembers that is a change, and the user hears of it.
#[test]
fn a_change_that_the_new_phone_could_not_see_is_told() {
    let harness = RealIdentityHarness::new();
    let setup = Setup::new(&harness);
    block_on(async {
        let alice = setup.key_account(750).await;
        let bob = setup.key_account(751).await;
        let bob_id = bob.user_id();
        alice.check(&bob_id).await;
        let body = backup_of(&alice).await;
        setup.reset_cross_signing(&bob).await;
        bob.identity.publish_declaration().await.unwrap();

        let new = restored(&setup, &body, 752).await;
        let seen = new.check_contact(&bob_id).await.unwrap();
        assert_eq!(seen.verdict(), IdentityVerdict::NoObjection);
        let mut events = new.subscribe();
        take(&new, &body, Origin::Own).await.unwrap();
        let told = new.last_check(&bob_id).await.unwrap().expect("it was checked");
        assert_eq!(told.verdict(), IdentityVerdict::Changed);
        assert_eq!(drain(&mut events), [IdentityEvent::ContactChanged(told.clone())]);
        // Also after a restart, and nobody hears of it twice.
        let new = Arc::new(restarted(&new));
        let mut events = new.subscribe();
        assert_eq!(new.last_check(&bob_id).await.unwrap(), Some(told.clone()));
        take(&new, &body, Origin::Own).await.unwrap();
        assert_eq!(new.check_contact(&bob_id).await.unwrap(), told);
        assert_eq!(drain(&mut events), []);
    });
}

/// What is not the user's own is only read: into an archive of its own, from
/// which it can be written once more.
#[test]
fn a_backup_of_somebody_else_is_only_read() {
    let harness = RealIdentityHarness::new();
    let setup = Setup::new(&harness);
    block_on(async {
        let (alice, _) = old_phone(&setup, 700).await;
        let body = backup_of(&alice).await;
        let mallory = setup.key_account(710).await;
        let mallory = Arc::new(restarted(&mallory.identity));
        let nobody = setup.phone(711).identity;
        let regular = setup.regular_account("mallory", 712).await;
        let regular = next_phone(&setup, &regular.user_id(), 713).await;
        for phone in [&*mallory, &nobody, &*regular] {
            let looks = || harness.keys(phone).looks.load(Ordering::Relaxed);
            let before = looks();
            assert_eq!(phone.backup_origin(&front_of(&body)).await.unwrap(), Origin::Unknown);
            assert_eq!(looks(), before, "that needs no server");
        }
        let before = rows(&*mallory.archive).await;
        for origin in [Origin::Own, Origin::BeforeRotation, Origin::Unknown] {
            let refused = take(&mallory, &body, origin).await.unwrap_err();
            assert_eq!(code(refused), (ErrorKind::Forbidden, backup_codes::NOT_OWN.into()));
        }
        assert_eq!(rows(&*mallory.archive).await, before);

        let archive: Arc<dyn Archive> = Arc::new(MemoryArchive::new());
        let mut import = Import::to_read(BackupReader::from_body(), archive.clone(), false);
        import.push(&body).await.unwrap();
        let read = import.end().await.unwrap();
        assert_eq!(
            read,
            Imported {
                room_keys: 0,
                unsent: 0,
                ..ALL
            }
        );
        // Of the records only those with the names of a community and of the
        // people in it.
        let mut expected = rows(&*alice.identity.archive).await;
        expected.retain(|row| match row {
            ArchiveRow::Setting { .. } | ArchiveRow::Unread { .. } => false,
            ArchiveRow::Record { module, key, .. } => module == "community" && !key.starts_with("report/"),
            ArchiveRow::Conversation(_) | ArchiveRow::Message(_) => true,
        });
        assert!(matches!(
            &expected[..3],
            [
                ArchiveRow::Record { .. },
                ArchiveRow::Record { .. },
                ArchiveRow::Conversation(_)
            ]
        ));
        assert_eq!(rows(&*archive).await, expected);

        let front = Front {
            identity: None,
            secrets: BackupSecrets::default(),
            ..front_of(&body)
        };
        // Whatever else an archive has.
        let others = vec![
            record("dm", "out/1"),
            Mutation::SetSetting {
                key: "privacy.never_use_server".to_owned(),
                value: Some(json!(true)),
            },
            Mutation::SetUnread {
                conversation: ConversationId::new("c-chat"),
                count: 3,
            },
        ];
        archive.commit(others).await.unwrap();
        let mut export = Export::again(BackupWriter::to_body(&front), archive);
        let mut again = Vec::new();
        while let Some(next) = export.next().await.unwrap() {
            again.extend_from_slice(&next);
        }
        let once_more: Arc<dyn Archive> = Arc::new(MemoryArchive::new());
        let mut import = Import::to_read(BackupReader::from_body(), once_more.clone(), false);
        import.push(&again).await.unwrap();
        assert_eq!(import.end().await.unwrap(), read);
        assert_eq!(rows(&*once_more).await, expected);
    });
}

/// A file is read to its end first. Of one that is not whole the user can
/// have what is before the damage.
#[test]
fn a_damaged_file_brings_what_is_before_the_damage() {
    let harness = RealIdentityHarness::new();
    let setup = Setup::new(&harness);
    block_on(async {
        let (alice, _) = old_phone(&setup, 720).await;
        let password = Password::new("a password for a file");
        let params = KdfParams::new(19_456, 2).unwrap();
        let front = alice.identity.backup_front(&alice.user_id()).await.unwrap();
        let writer = BackupWriter::to_file(&front, &password, params, &SeededRng::new(721)).unwrap();
        let (file, _) = written(&alice.identity, writer).await;
        let opened = Header::parse(&file).unwrap().unlock(&password).unwrap();
        let checked = |bytes: &[u8]| {
            let mut check = Check::new(BackupReader::from_file(opened.again()));
            for piece in bytes[HEADER_BYTES..].chunks(4096) {
                check.push(piece)?;
            }
            check.end()
        };
        checked(&file).unwrap();
        let damaged = |error| assert_eq!(code(error), (ErrorKind::InvalidInput, backup_codes::DAMAGED.into()));
        let mut flipped = file.clone();
        let middle = file.len() / 2;
        flipped[middle] ^= 1;
        for broken in [&flipped[..], &file[..middle], &file[..file.len() - 1]] {
            damaged(checked(broken).unwrap_err());
            let mut taken = Vec::new();
            for accept in [false, true] {
                let new = next_phone(&setup, &alice.user_id(), 722).await;
                new.restore_from_backup(&front).await.unwrap();
                let mut import = Import::into_account(
                    BackupReader::from_file(opened.again()),
                    new.clone(),
                    Chats::new(&new.archive),
                    ImportSource::File,
                    Origin::Own,
                    accept,
                );
                let mut outcome = Ok(true);
                for piece in broken[HEADER_BYTES..].chunks(4096) {
                    outcome = import.push(piece).await;
                    if !matches!(outcome, Ok(true)) {
                        break;
                    }
                }
                let ended = match outcome {
                    Ok(_) => import.end().await,
                    Err(error) => Err(error),
                };
                match ended {
                    Ok(imported) if accept => {
                        assert_eq!(private_keys(&new).await, private_keys(&alice.identity).await);
                        taken.push((imported, rows(&*new.archive).await));
                    }
                    Err(error) if !accept => damaged(error),
                    other => panic!("{other:?}"),
                }
            }
            let [(imported, there)] = &taken[..] else {
                panic!("one of them")
            };
            assert!(imported.damaged);
            assert!(imported.messages < 700 || broken.len() == file.len() - 1);
            let all = rows(&*alice.identity.archive).await;
            let mut messages = there.iter().filter(|row| matches!(row, ArchiveRow::Message(_)));
            assert!(messages.all(|row| all.contains(row)));
        }
    });
}

/// What has no place on this phone costs only itself, and is counted.
#[test]
fn what_cannot_be_taken_is_counted() {
    let harness = RealIdentityHarness::new();
    let setup = Setup::new(&harness);
    block_on(async {
        let alice = setup.key_account(725).await;
        alice.identity.set_up_record_key(None).await.unwrap();
        let mut front = alice.identity.backup_front(&alice.user_id()).await.unwrap();
        let alice = Arc::new(restarted(&alice.identity));
        let object = |line: Json| -> JsonObject { serde_json::from_value(line).unwrap() };
        let record = |module: &str, key: &str, value: &str| {
            let value = b64::encode(value.as_bytes());
            (
                LineKind::Record,
                object(json!({ "module": module, "key": key, "value": value })),
            )
        };
        let conversation = |id: &str| {
            let line = json!({ "id": id, "kind": "channel", "last_activity": 1, "data": { "space": "!s" } });
            (LineKind::Conversation, object(line))
        };
        let message = |conversation: &str, id: &str, content: Json| {
            let line =
                json!({ "conversation": conversation, "id": id, "sender": "@a:b", "timestamp": 1, "content": content });
            (LineKind::Message, object(line))
        };
        let carol = "@ucarolaaaaaaaaaaa:hs1.usir.test";
        let root = account_id::root_id(&[1; 32]);
        let taken = async |front: &Front, lines: &[(LineKind, JsonObject)]| {
            let mut writer = BackupWriter::to_body(front);
            for (kind, line) in lines {
                assert!(writer.archive(*kind, line));
            }
            let mut import = importing(&alice, &Chats::new(&alice.archive), Origin::Own);
            import.push(&writer.finish()).await.unwrap();
            import.end().await.unwrap()
        };
        let left_out = |left_out| Imported {
            left_out,
            ..Imported::default()
        };

        let before = rows(&*alice.archive).await;
        for (line, why) in [
            (record("identity", &format!("accepted/{carol}"), "{}"), "cannot be read"),
            (
                record(
                    "identity",
                    &format!("accepted/@k{root}:hs1.usir.test"),
                    r#"{"master_key":"a","from":{"kind":"confirmed"}}"#,
                ),
                "of a key identity",
            ),
            (
                record("identity", &format!("root/{root}"), r#"{"chain":{"keys":[]}}"#),
                "cannot be read",
            ),
            (record("identity", &format!("in_person/{carol}"), "1"), "cannot be read"),
            (record("identity", &format!("mismatch/{carol}"), "{}"), "cannot be read"),
            (
                record(
                    "identity",
                    &format!("mismatch/{carol}"),
                    r#"{"master_key":"a","from":{"kind":"confirmed"}}"#,
                ),
                "not scanned",
            ),
            (record("identity", "standing", r#"{"leaked":"all"}"#), "cannot be read"),
            (
                record("identity", "storage_keys", r#"{"keys":[{"iv":"a","from":"shown"}]}"#),
                "cannot be read",
            ),
            (
                record(
                    "identity",
                    "storage_keys",
                    r#"{"keys":[{"iv":"a","mac":"b","from":"typed"}]}"#,
                ),
                "only typed there",
            ),
            (record("identity", &format!("check/{carol}"), "{}"), "not carried"),
            (record("identity", "declaration", "{}"), "not carried"),
            (record("identity", "later/1", "{}"), "of a later version"),
            (record("later", "a", ""), "of a later version"),
            (record("dm", "later-kind/1", ""), "of a later version"),
            (
                (LineKind::Setting, object(json!({ "key": "device.this", "value": 1 }))),
                "not carried",
            ),
            ((LineKind::Setting, object(json!({ "key": "privacy.a" }))), "no value"),
            (
                (LineKind::Conversation, object(json!({ "id": "a", "kind": "group" }))),
                "of no kind",
            ),
        ] {
            assert_eq!(taken(&front, &[line]).await, left_out(1), "{why}");
        }
        assert_eq!(rows(&*alice.archive).await, before);

        // A conversation that was not taken takes its messages along.
        let unknown = (
            LineKind::Conversation,
            object(json!({ "id": "a", "kind": "group", "data": {} })),
        );
        let lines = [
            unknown,
            message("a", "1", json!({})),
            message("a", "2", json!({})),
            conversation("b"),
            message("b", "1", json!("only a text")),
            message("b", "2", json!({})),
        ];
        let expected = Imported {
            conversations: 1,
            messages: 2,
            ..left_out(3)
        };
        assert_eq!(taken(&front, &lines).await, expected);

        // Keys of a later version: this one leaves them alone.
        let now = sealed_with(&alice).await;
        let later = r#"{"key":"?","v":2}"#.to_owned();
        front.secrets.record_key = Some(Zeroizing::new(later));
        let imported = taken(&front, &[]).await;
        assert!(imported.needs_update);
        assert_eq!(sealed_with(&alice).await, now);
    });
}

/// The declaration in a backup may be later than anything that the server
/// still shows. The next one of the new phone is later than it.
#[test]
fn the_next_declaration_is_later_than_the_one_in_the_backup() {
    let harness = RealIdentityHarness::new();
    let setup = Setup::new(&harness);
    block_on(async {
        let alice = setup.key_account(730).await;
        let user = alice.user_id();
        let declared = |identity: &DeviceIdentity| {
            let user = identity.session_user().unwrap();
            match harness.declaration(&user) {
                Some(FakeDeclaration::Signed { ts, .. }) => ts,
                other => panic!("{other:?}"),
            }
        };
        let first = declared(&alice.identity);
        let body = backup_of(&alice).await;
        for with_import in [false, true] {
            harness.set_declaration(&user, None);
            let new = match with_import {
                // The seed was here before the backup.
                true => {
                    let new = setup.on_a_new_phone(&alice, 731).await;
                    let new = Arc::new(restarted(&new.identity));
                    new.write_record(DECLARATION_RECORD.to_owned(), None).await.unwrap();
                    take(&new, &body, Origin::Own).await.unwrap();
                    new
                }
                false => {
                    let new = restored(&setup, &body, 732).await;
                    new.import_keys(&front_of(&body)).await.unwrap();
                    new
                }
            };
            new.publish_declaration().await.unwrap();
            assert_eq!(declared(&new), first + 1);
        }
        // It goes with the key identity.
        let phone = setup.phone(733);
        phone.identity.restore_from_backup(&front_of(&body)).await.unwrap();
        let kept = phone.identity.archive.record(MODULE, DECLARED_TS_RECORD).await.unwrap();
        let signed = alice.identity.archive.record(MODULE, DECLARATION_RECORD).await.unwrap();
        assert!(kept.is_some() && kept == signed);
        phone.identity.forget_key_identity().await.unwrap();
        let kept = phone.identity.archive.record(MODULE, DECLARED_TS_RECORD).await.unwrap();
        assert_eq!(kept, None);
        // One from before a rotation says nothing about the present chain.
        setup.rotate(&alice).await;
        let mut front = alice.identity.key_file_front().await.unwrap();
        let earlier = front_of(&body).identity.unwrap().declaration;
        front.identity.as_mut().unwrap().declaration = earlier;
        phone.identity.restore_from_backup(&front).await.unwrap();
        let kept = phone.identity.archive.record(MODULE, DECLARED_TS_RECORD).await.unwrap();
        assert_eq!(kept, None);
    });
}

/// The server is back at an earlier identity of the account, and this phone
/// goes by it. What it hands on to the next one is the latest declaration that
/// it has had.
#[test]
fn a_backup_has_the_latest_declaration_of_the_phone() {
    let harness = RealIdentityHarness::new();
    let setup = Setup::new(&harness);
    block_on(async {
        let alice = setup.key_account(735).await;
        let user = alice.user_id();
        let (first, shown) = (harness.declaration(&user), setup.server.shown_identity(&user).unwrap());
        let keys = alice.client.export_private_keys().await.unwrap();
        setup.go_on_with_rotation(&alice).await;
        let latest = alice.identity.last_signed().await.unwrap();
        setup.server.show_identity(&user, &shown).unwrap();
        harness.set_declaration(&user, first);
        let phone = setup.on_a_new_phone(&alice, 736).await;
        phone.client.import_private_keys(&keys).await.unwrap();
        let found = phone.identity.check_own_declaration().await.unwrap();
        assert_eq!(found, OwnDeclaration::Published);
        assert_ne!(phone.identity.last_signed().await.unwrap(), latest);
        let backup = phone.identity.backup_front(&user).await.unwrap();
        assert_eq!(backup.identity.unwrap().declaration, latest);
        let key_file = phone.identity.key_file_front().await.unwrap();
        assert_eq!(key_file.identity.unwrap().declaration, latest);
    });
}

/// Whoever has lost the key keeps the messages at least: a backup is written
/// without it, which can later only be read. While the phone is locked, or
/// needs a newer app, the key is not lost.
#[test]
fn a_backup_without_the_key_has_everything_else() {
    let harness = RealIdentityHarness::new();
    let setup = Setup::new(&harness);
    block_on(async {
        let (alice, _) = old_phone(&setup, 750).await;
        let (identity, user) = (&alice.identity, alice.user_id());
        let whole = identity.backup_front(&user).await.unwrap();
        assert!(whole.identity.is_some() && whole.secrets.record_key.is_some());
        harness.set_phone_locked(identity, true);
        let error = identity.backup_front(&user).await.unwrap_err();
        assert_eq!(error.code, store_codes::LOCKED);
        harness.set_phone_locked(identity, false);

        harness.lose_seed(identity);
        let front = identity.backup_front(&user).await.unwrap();
        assert!(front.identity.is_none());
        assert_eq!((&front.user_id, &front.secrets), (&user, &whole.secrets));
        assert_eq!(identity.backup_origin(&front).await.unwrap(), Origin::Unknown);
        let (_, exported) = written(identity, BackupWriter::to_body(&front)).await;
        assert_eq!((exported.messages, exported.room_keys), (700, 1));
        // A backup from before that brings the key back.
        identity.restore_from_backup(&whole).await.unwrap();
        assert!(identity.backup_front(&user).await.unwrap().identity.is_some());

        // Whose record key it is, only the key identity can tell.
        harness.make_key_identity_unreadable(identity, false).await;
        let front = identity.backup_front(&user).await.unwrap();
        assert!(front.identity.is_none() && front.secrets.record_key.is_none());
        assert_eq!(front.secrets.master, whole.secrets.master);
        identity.discard_unreadable_key_identity().await.unwrap();
        identity.restore_from_backup(&whole).await.unwrap();
        harness.make_key_identity_unreadable(identity, true).await;
        let error = identity.backup_front(&user).await.unwrap_err();
        assert_eq!(error.code, codes::KEY_IDENTITY_NEWER);

        // The key that waits on the phone of a regular account is not its own.
        let bob = setup.regular_account("bob", 755).await;
        let made = bob.identity.create_key_identity(SERVER, MnemonicLanguage::English);
        made.await.unwrap();
        for newer in [false, true] {
            harness.make_key_identity_unreadable(&bob.identity, newer).await;
            let front = bob.identity.backup_front(&bob.user_id()).await.unwrap();
            assert!(front.identity.is_none() && front.secrets.master.is_some());
        }
    });
}

/// The seed comes back with a backup or a key file, also that of a key which
/// replaced another.
#[test]
fn a_lost_seed_comes_back_with_a_file() {
    let harness = RealIdentityHarness::new();
    let setup = Setup::new(&harness);
    block_on(async {
        let alice = setup.key_account(757).await;
        let identity = &alice.identity;
        for _ in 0..2 {
            let own = identity.own_key_identity().await.unwrap().unwrap();
            let opens = identity.recovery_secret().await.unwrap();
            for front in [
                identity.key_file_front().await.unwrap(),
                identity.backup_front(&own.user_id).await.unwrap(),
            ] {
                harness.lose_seed(identity);
                let error = identity.key_file_front().await.unwrap_err();
                assert_eq!(error.code, codes::KEY_IDENTITY_UNREADABLE);
                assert_eq!(identity.restore_from_backup(&front).await.unwrap(), own);
                assert_eq!(identity.recovery_secret().await.unwrap(), opens);
            }
            setup.rotate(&alice).await;
        }
    });
}

/// The key identity on a phone is not replaced by the one of a backup.
#[test]
fn another_key_identity_is_not_replaced() {
    let harness = RealIdentityHarness::new();
    let setup = Setup::new(&harness);
    block_on(async {
        let alice = setup.key_account(740).await;
        let bob = setup.key_account(741).await;
        let key_file = alice.identity.key_file_front().await.unwrap();
        assert_eq!(
            bob.identity.restore_from_backup(&key_file).await.unwrap_err().code,
            codes::KEY_IDENTITY_EXISTS
        );
        // The one that is here is fine, and so it is again.
        for _ in 0..2 {
            let own = alice.identity.restore_from_backup(&key_file).await.unwrap();
            assert_eq!(Some(own), alice.identity.own_key_identity().await.unwrap());
        }
        // The same key before a rotation is another key.
        setup.rotate(&alice).await;
        assert_eq!(
            alice.identity.restore_from_backup(&key_file).await.unwrap_err().code,
            codes::KEY_IDENTITY_EXISTS
        );
    });
}
