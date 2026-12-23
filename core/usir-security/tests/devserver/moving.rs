// SPDX-License-Identifier: AGPL-3.0-only

//! An account moves to another phone face to face
//! (`docs/protocol/wp4-migration.md`), and only the phones are not real: two
//! clients of the account on the development servers, their archives on the
//! disk, and between them a connection over a network interface of this
//! machine. The rules are tested on stand-ins
//! (`src/provider/tests/migrating.rs`); this shows that
//!
//! - real devices tell who they are, and find each other;
//! - the new phone reads what was written before it was there, also what
//!   came at the last moment, when nobody knew it yet;
//! - it holds the encryption identity afterwards, so others send it their
//!   room keys, and it knows whom the user has verified.
//!
//! This machine needs an interface with a private address, as every one that
//! runs the development environment has.

use async_trait::async_trait;
use futures::StreamExt as _;
use usir_p2p::local::{LanConnector, LanTimeouts};
use usir_security::backup::import::Imported;
use usir_security::links::{Link, Site};
use usir_security::migration::{NewPhone, OldPhone, Rest, State};
use usir_types::archive::{
    ArchiveRow, ConversationKind, ConversationRecord, ImportSource, MessageRecord, ModuleImport, ModuleImported,
    Mutation,
};
use usir_types::matrix::{CreateRoom, EventEncryption, KeyRule, StateEvent};
use usir_types::{Archive, ConversationId, EventId, MasterKey, MessageId, Result};

use super::*;

/// The new phone has nothing but the mnemonic, and both make the same key
/// from it.
#[test]
fn a_key_identity_moves_from_phone_to_phone() {
    usir_testkit::block_on(async {
        let world = World::new();
        let server = world.server_name(&world.first).await;
        let old = world.phone(&world.first).await;
        let created = old.identity.create_key_identity(&server, MnemonicLanguage::English);
        let created = created.await.expect("create a key identity");
        old.log_in(&world.key_login(&old, true).await).await;
        old.matrix.bootstrap_cross_signing().await.expect("cross-signing");
        old.identity.publish_declaration().await.expect("publish");
        old.identity.set_up_record_key(None).await.expect("a record key");
        let mut chat = Chat::begin(&world, &old).await;

        let new = world.phone(&world.first).await;
        let restored = new.identity.restore_key_identity(created.mnemonic.expose(), &server);
        restored.await.expect("restore from the mnemonic");
        let login = world.key_login(&new, false).await;
        assert_eq!(login["takeover_required"], json!(true));
        new.log_in(&login).await;

        let had_digits = chat.moves(&old, &new).await;
        assert!(!had_digits, "the phones know each other");

        // The new phone takes the account over, which logs the old one out.
        new.post(&format!("{AUTH}/takeover/complete"), &json!({ "v": 1 })).await;
        old.matrix.sync_once(SYNC_TIMEOUT).await.expect_err("it is logged out");
        chat.goes_on(&new).await;
    });
}

/// The new phone has only logged in, and the user types the digits.
#[test]
fn a_regular_account_moves_after_the_digits() {
    usir_testkit::block_on(async {
        let world = World::new();
        let old = world.regular(&world.first).await;
        old.matrix.bootstrap_cross_signing().await.expect("cross-signing");
        let recovery = RecoverySecret::Key(old.matrix.generate_recovery_key().expect("a recovery key"));
        old.matrix.enable_recovery(&recovery).await.expect("secret storage");
        let record_key = old.identity.set_up_record_key(Some(&recovery));
        record_key.await.expect("a record key");
        let mut chat = Chat::begin(&world, &old).await;

        let new = world.another_device(&old).await;
        let had_digits = chat.moves(&old, &new).await;
        assert!(had_digits, "only the user can say that this is the old phone");
        chat.goes_on(&new).await;
    });
}

/// A direct chat of the old phone with Bob on the other server, whom the user
/// has verified in person.
struct Chat {
    bob: Phone,
    of_bob: MasterKey,
    room: RoomId,
    /// What was said.
    said: Vec<(EventId, &'static str)>,
}

impl Chat {
    async fn begin(world: &World, old: &Phone) -> Self {
        let bob = world.regular(&world.second).await;
        bob.matrix.bootstrap_cross_signing().await.expect("cross-signing");
        let of_bob = bob.own().await.master_key.expect("a master key");
        let scanned = ScannedIdentity {
            master_key: of_bob.clone(),
            current_key: None,
        };
        let verified = old.identity.verify_in_person(&bob.id(), &scanned).await;
        assert!(verified.expect("scan").verified_in_person);

        let request = CreateRoom {
            invite: vec![bob.id()],
            is_direct: true,
            initial_state: vec![StateEvent::new("org.usir.dm", json!({ "v": 1 }))],
            ..CreateRoom::default()
        };
        let room = old.matrix.create_room(request).await.expect("a direct chat");
        let invited = |item: &SyncItem| matches!(item, SyncItem::Invited { room_id, .. } if *room_id == room);
        bob.hears("the invite", invited).await;
        bob.matrix.join(&room).await.expect("join");
        let of_old = old.own().await.master_key.expect("a master key");
        old.is_with(&room, &bob.id(), &of_bob).await;
        bob.is_with(&room, &old.id(), &of_old).await;

        let mut chat = Self {
            bob,
            of_bob,
            room,
            said: Vec::new(),
        };
        let event = old.says(&chat.room, "from the old phone").await;
        chat.said.push((event, "from the old phone"));
        chat.bob_says("from bob").await;
        for (event, body) in &chat.said {
            old.reads(&chat.room, event, body).await;
        }
        chat
    }

    async fn bob_says(&mut self, body: &'static str) {
        let event = self.bob.says(&self.room, body).await;
        self.said.push((event, body));
    }

    /// Everything goes from `old` to `new`, which has just logged in. Gives
    /// whether the user had digits to type.
    async fn moves(&mut self, old: &Phone, new: &Phone) -> bool {
        self.fills(&old.archive).await;
        // The new phone is in the room as well, and nobody sends it a key:
        // only the old one can hand it over, when it gets it in time.
        let new_key = self.bob.matrix.discard_outbound_room_keys().await;
        new_key.expect("the next message has another room key");
        self.bob_says("at the last moment").await;
        let (event, last) = self.said.last().expect("it was said");
        let arrived = |item: &SyncItem| matches!(item, SyncItem::Timeline(got) if got.event_id == *event);
        new.hears("the message at the last moment", arrived).await;
        for (event, _) in &self.said {
            let got = new.matrix.event(&self.room, event).await.expect("fetch a message");
            assert_eq!(got.encryption, EventEncryption::UnableToDecrypt);
        }
        assert!(!new.own().await.has_private_keys);

        let rest = LastSync {
            matrix: old.matrix.clone(),
            identity: old.identity.clone(),
            until: (self.room.clone(), event.clone()),
        };
        let (moved, had_digits) = face_to_face(old, new, rest).await;
        let expected = Imported {
            conversations: 1,
            messages: 2,
            // One of the old phone, and two of Bob.
            room_keys: 3,
            ..Imported::default()
        };
        assert_eq!(moved, expected);
        assert_eq!(carried(new).await, carried(old).await);

        // The encryption identity, and with it the record key.
        let (own, of_old) = (new.own().await, old.own().await);
        assert!(own.has_private_keys && own.device_signed, "{own:?}");
        assert_eq!(own.master_key, of_old.master_key);
        let record = json!({ "v": 1, "room_id": self.room.as_str(), "peer": self.bob.id() });
        let sealed = old.identity.seal(CTX, &self.room, &record).await.expect("seal");
        let opened = new.identity.unseal(CTX, &self.room, &sealed).await.expect("unseal");
        assert_eq!(opened, Unsealed::Record(record));

        for (event, body) in &self.said {
            new.reads(&self.room, event, body).await;
        }
        assert_eq!(*last, "at the last moment");
        let check = new.identity.check_contact(&self.bob.id()).await.expect("check");
        assert!(check.verified_in_person, "{check:?}");
        had_digits
    }

    /// What the modules of the old phone have of the chat.
    async fn fills(&self, archive: &SqlArchive) {
        let conversation = ConversationId::new(format!("dm/{}", self.room));
        let begin = DevClock.now();
        let mut mutations = vec![Mutation::PutConversation(ConversationRecord {
            id: conversation.clone(),
            kind: ConversationKind::Direct,
            room_id: Some(self.room.clone()),
            last_activity: begin,
            data: json!({ "peer": self.bob.id(), "master_key": self.of_bob }),
        })];
        for (event, body) in &self.said {
            mutations.push(Mutation::InsertMessage(MessageRecord {
                conversation: conversation.clone(),
                id: MessageId::new(event.as_str()),
                sender: self.bob.id(),
                timestamp: begin,
                event_id: Some(event.clone()),
                content: json!({ "msgtype": "m.text", "body": body }),
            }));
        }
        archive.commit(mutations).await.expect("fill the archive");
    }

    /// Bob writes to the new phone, which nobody but the account's identity
    /// has introduced to him, and gets an answer.
    async fn goes_on(&mut self, new: &Phone) {
        let session = new.matrix.session().expect("logged in");
        let known = async || {
            let devices = self.bob.matrix.devices(&session.user_id).await.expect("the devices");
            devices
                .iter()
                .any(|device| device.device_id == session.device_id && device.signed_by.is_some())
        };
        self.bob.until("the new phone", known).await;
        self.bob_says("to the new phone").await;
        let (event, body) = self.said.last().expect("it was said");
        new.reads(&self.room, event, body).await;
        new.is_with(&self.room, &self.bob.id(), &self.of_bob).await;
        let answer = new.says(&self.room, "from the new phone").await;
        self.bob.reads(&self.room, &answer, "from the new phone").await;
    }
}

/// The user holds both phones, scans the code of the new one with the old one,
/// and types the digits of the old one on the new one. Gives what came over,
/// and whether there were digits.
async fn face_to_face(old: &Phone, new: &Phone, rest: LastSync) -> (Imported, bool) {
    let connector = || {
        let clock = Arc::new(DevClock);
        Arc::new(LanConnector::new(clock, rng(), LanTimeouts::default()))
    };
    let new_phone = NewPhone {
        connector: connector(),
        identity: new.identity.clone(),
        direct_chats: Arc::new(AsTheyAre(new.archive.clone())),
        site: Site::OFFICIAL,
    };
    let receiving = new_phone.receive();
    let mut on_new = receiving.states();
    let link = loop {
        match on_new.next().await.expect("a QR code") {
            State::ShowCode { link, .. } => break link,
            State::Failed { error } => panic!("no QR code: {error}"),
            _ => {}
        }
    };
    let Ok(Link::Migration(code)) = Site::OFFICIAL.parse(&link) else {
        panic!("not a QR code for moving");
    };
    let old_phone = OldPhone {
        connector: connector(),
        identity: old.identity.clone(),
        rest: Arc::new(rest),
    };
    let sending = old_phone.send(code);
    let mut on_old = sending.states();
    let mut had_digits = false;
    let sent = loop {
        match on_old.next().await.expect("the end") {
            State::ShowDigits { digits } => {
                had_digits = true;
                while on_new.next().await.expect("the question") != State::EnterDigits {}
                assert!(receiving.enter_digits(&digits).expect("it asks for them"));
            }
            State::Done { imported } => break imported,
            State::Failed { error } => panic!("the old phone: {error}"),
            _ => {}
        }
    };
    match on_new.collect::<Vec<_>>().await.pop() {
        Some(State::Done { imported }) => assert_eq!(imported, sent),
        other => panic!("the new phone: {other:?}"),
    }
    (sent, had_digits)
}

/// The rest of the old phone, as far as it matters here: before it stops, it
/// syncs until it can read the last message.
struct LastSync {
    matrix: Arc<MatrixClient>,
    identity: Arc<DeviceIdentity>,
    until: (RoomId, EventId),
}

#[async_trait]
impl Rest for LastSync {
    async fn stop(&self) -> Result<()> {
        let (room, event) = &self.until;
        loop {
            for item in &self.matrix.sync_once(SYNC_TIMEOUT).await? {
                self.identity.handle(item).await?;
            }
            let got = self.matrix.event(room, event).await?;
            if matches!(got.encryption, EventEncryption::Decrypted { .. }) {
                return Ok(());
            }
        }
    }

    async fn go_on(&self) {
        panic!("everything went to the new phone");
    }
}

/// The direct chats of the new phone, which take in everything as it is.
struct AsTheyAre(Arc<SqlArchive>);

#[async_trait]
impl ModuleImport for AsTheyAre {
    async fn import(&self, rows: Vec<ArchiveRow>, from: ImportSource) -> Result<ModuleImported> {
        assert_eq!(from, ImportSource::OldPhone);
        let skipped = self.0.import(rows).await?.skipped;
        Ok(ModuleImported { skipped, unsent: 0 })
    }
}

/// What a phone has in its archive for another one, but for the record of an
/// accepted contact, in which the new phone notes that it has it from there.
async fn carried(phone: &Phone) -> Vec<ArchiveRow> {
    let rows = phone.archive.export(None, 1000).await.expect("the archive");
    let accepted = |row: &ArchiveRow| matches!(row, ArchiveRow::Record { key, .. } if key.starts_with("accepted/"));
    rows.into_iter()
        .filter(|row| row.is_carried() && !accepted(row))
        .collect()
}

impl Phone {
    /// Syncs until something comes that is like `this`.
    async fn hears(&self, what: &str, this: impl Fn(&SyncItem) -> bool) {
        let deadline = DevClock.now().saturating_add(STEP);
        while !self.sync().await.iter().any(&this) {
            assert!(DevClock.now() < deadline, "{} waited {STEP:?} for {what}", self.id());
        }
    }

    /// Registers `peer` as the other side of the direct chat `room`, once
    /// this phone knows the room.
    async fn is_with(&self, room: &RoomId, peer: &UserId, master_key: &MasterKey) {
        let rule = KeyRule::Direct {
            peer: peer.clone(),
            master_key: master_key.clone(),
        };
        let registered = async || self.matrix.set_key_rule(room, rule.clone()).await.is_ok();
        self.until("the room", registered).await;
    }

    async fn says(&self, room: &RoomId, body: &str) -> EventId {
        let content = json!({ "msgtype": "m.text", "body": body });
        let sent = self.matrix.send_message(room, "m.room.message", content).await;
        sent.expect("send a message")
    }

    /// Syncs until this phone reads `event`, which says `body`.
    async fn reads(&self, room: &RoomId, event: &EventId, body: &str) {
        let read = async || {
            let got = self.matrix.event(room, event).await;
            got.is_ok_and(|got| {
                matches!(got.encryption, EventEncryption::Decrypted { .. }) && got.content["body"] == body
            })
        };
        self.until(body, read).await;
    }
}
