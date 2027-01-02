// SPDX-License-Identifier: AGPL-3.0-only

//! What the operators of the two servers can do to a direct chat while one
//! side has no phone: the second group of adversarial tests (WP5 acceptance
//! item 18), with whole apps. The new phone knows nothing but what the server
//! gives it, and the tests play the operators:
//!
//! - The one of the peer's server gives the account of the peer another
//!   identity, and a device that belongs to it. Which identity the peer had,
//!   this account has noted on its server. So the device gets nothing from
//!   the new phone, not one key, the chat says that the identity changed, and
//!   what the device writes does not show.
//! - The one of the account's own server deletes what it has noted, changes
//!   it, or puts what belongs to another chat in its place, and lets a third
//!   account into a chat. Then the members of the room say who the peer is,
//!   which counts once the user has confirmed it; where there are two, the
//!   user says which one it is. Until then nobody gets anything, and the next
//!   new phone asks again. Rooms of another kind that the operator makes out
//!   to be chats do not show.
//!
//! What else can go wrong there is tested with fakes
//! (`usir-dm/tests/engine/restored.rs`).

use std::collections::BTreeSet;

use futures::StreamExt;
use serde_json::Map;
use usir_community::events::ORIGIN_FIELD;
use usir_dm::delivery::{DM_KEY, MSG, RECORD_MODULE};
use usir_dm::engine::{ChatAlert, Progress, WaitsFor};
use usir_dm::events::{MARKER, PEER_RECORD};
use usir_dm::view::{self, ChatView};
use usir_types::crypto::CrossSigningReset;
use usir_types::matrix::{CreateRoom, EventEncryption, KeyRule, StateEvent, codes};
use usir_types::{Archive, ConversationId, MessageId};

use super::account::Phone;
use super::apps::{eventually, run};
use super::online::App;
use super::restoring::{PASSWORD, app_of, has_backed_up, log_out};
use super::*;

impl App {
    pub(super) fn token(&self) -> String {
        self.matrix().session().unwrap().access_token
    }

    /// Waits until the account has noted on its server who the peer of `chat`
    /// is.
    async fn has_noted_the_peer(&self, chat: &ConversationId) {
        let (matrix, room) = (self.matrix(), room_of(chat));
        let has_noted = async || matrix.room_account_data(&room, PEER_RECORD).await.unwrap().is_some();
        eventually("nothing says who the peer is", has_noted).await;
    }

    /// Waits until all that the user has written in `chat` waits for the
    /// identity of the peer.
    async fn keeps_everything(&self, chat: &ConversationId) {
        let progress = async || {
            let progress = self
                .online
                .with(|modules| async move { Ok(modules.chats.progress(chat)) });
            progress.await.unwrap().next().await.unwrap()
        };
        eventually("the messages do not wait", async || {
            let progress = progress().await;
            let waits = Progress::Waits(WaitsFor::PeerIdentity);
            !progress.is_empty() && progress.iter().all(|message| message.progress == waits)
        })
        .await;
    }

    /// Waits until the archive keeps something of the engine under `prefix`, or
    /// with `is_there` false until it keeps nothing there.
    async fn keeps_under(&self, prefix: &str, is_there: bool) {
        let archive = self.account.state().archive.unwrap();
        let kept = async || archive.records(RECORD_MODULE, prefix).await.unwrap();
        let what = format!("{prefix} does not get like that");
        eventually(&what, async || kept().await.is_empty() != is_there).await;
    }

    /// All chats in the list, once the phone has looked into every room that
    /// may be one.
    async fn all_chats(&self) -> BTreeSet<ConversationId> {
        self.keeps_under("found/", false).await;
        let archive = self.account.state().archive.unwrap();
        let list = view::chats(archive, Arc::new(SystemClock)).next().await.unwrap();
        list.into_iter().map(|row| row.chat.id).collect()
    }

    /// The user says that it is `peer` whom `chat` is with.
    async fn chooses(&self, chat: &ConversationId, peer: &UserId) {
        let chosen = self
            .online
            .with(|modules| async move { modules.chats.choose_peer(chat, peer).await });
        chosen.await.unwrap();
    }
}

/// The app on a new phone of `person`, who has typed there what they had set
/// on the old one. That is gone.
pub(super) async fn comes_back(phone: &Phone, server: &Arc<SynapseHarness>, person: &str) -> App {
    let app = app_of(phone, server, person).await;
    let room_keys = app.online.restore_from_server(Some(PASSWORD)).await.unwrap();
    room_keys.await.unwrap();
    app
}

/// A device that an operator has, on an account of its own or on that of
/// somebody else.
struct Operated {
    server: Arc<SynapseHarness>,
    device: Device,
    session: Session,
}

impl Operated {
    async fn new(server: &Arc<SynapseHarness>, login: DevLogin) -> Self {
        let device = server.new_device(&server.address.url).await;
        let session = device.matrix.login_with_token(&login.login_token, &login.device_id);
        let session = session.await.unwrap();
        Self {
            server: server.clone(),
            device,
            session,
        }
    }

    /// The operator of the server lets this device into the direct chat
    /// `room`, in the name of the account that `token` belongs to.
    async fn gets_into(&self, room: &RoomId, token: &str) {
        let (dev, me) = (&self.server.dev, &self.session.user_id);
        let gets_in = async {
            let invite = format!("/_matrix/client/v3/rooms/{room}/invite");
            let invited = dev.post_json(&invite, token, &json!({ "user_id": me })).await;
            invited.unwrap();
            self.device.matrix.join(room).await.unwrap();
        };
        dev.dm_rule(&self.session.access_token).off(gets_in).await;
    }

    /// Writes `body` to `reader` in `room`, as an app would. This device was in
    /// it before its last sync.
    async fn writes(&self, room: &RoomId, reader: &UserId, body: &str) {
        let identity = self.device.crypto.fetch_peer_cross_signing(reader).await.unwrap();
        let rule = KeyRule::Direct {
            peer: reader.clone(),
            master_key: identity.master_key.unwrap(),
        };
        let (matrix, now) = (&self.device.matrix, SystemClock.now());
        matrix.set_key_rule(room, rule).await.unwrap();
        let id = MessageId::generate(now, &OsRng);
        let content = json!({
            "msgtype": "m.text",
            "body": body,
            DM_KEY: { "v": 1, "id": id, "seq": 1, "epoch": now, "clock": now },
        });
        matrix.send_message(room, MSG, content).await.unwrap();
    }

    /// Makes rooms that the server could take for direct chats with `user`: a
    /// space and a channel of a community that have the marker, a room that has
    /// a record instead, and one that `user` was only invited to. The operator
    /// lets them into the others with `token`.
    async fn makes_out_chats(&self, user: &UserId, token: &str, record: &Value) {
        let of_community = |field: &str, value| Map::from_iter([(field.to_owned(), value)]);
        let marker = StateEvent::new(MARKER, json!({ "v": 1 }));
        for (creation_content, is_marked, gets_in) in [
            (of_community("type", json!("m.space")), true, true),
            (of_community(ORIGIN_FIELD, json!({})), true, true),
            (Map::new(), false, true),
            (Map::new(), true, false),
        ] {
            let room = CreateRoom {
                invite: vec![user.clone()],
                is_direct: true,
                initial_state: is_marked.then(|| marker.clone()).into_iter().collect(),
                creation_content,
                ..CreateRoom::default()
            };
            let room = self.device.matrix.create_room(room).await.unwrap();
            let dev = &self.server.dev;
            if gets_in {
                let join = format!("/_matrix/client/v3/join/{room}");
                dev.post_json(&join, token, &json!({})).await.unwrap();
            }
            if !is_marked {
                let data = format!("/_matrix/client/v3/user/{user}/rooms/{room}/account_data/{PEER_RECORD}");
                dev.put_json(&data, token, record).await.unwrap();
            }
        }
    }

    /// This device has nothing of `sender`: nothing waits for it on its
    /// server, and it reads none of their messages in `room`, of which there
    /// are `messages`.
    async fn has_nothing_of(&self, sender: &UserId, room: &RoomId, messages: usize) {
        let waiting = waiting_from(sender, &self.server, &self.session.access_token).await;
        assert!(waiting.is_empty(), "{waiting:?}");
        self.device.matrix.sync_once(Duration::ZERO).await.unwrap();
        let events = messages_of(&self.server, &self.session.access_token, room, sender).await;
        assert_eq!(events.len(), messages);
        for event in events {
            let event = self.device.matrix.event(room, &event).await.unwrap();
            assert_eq!(event.encryption, EventEncryption::UnableToDecrypt);
        }
    }

    /// Waits until this device reads one of the messages of `sender` in
    /// `room`, and gives that.
    async fn reads(&self, room: &RoomId, sender: &UserId) -> Value {
        let read = std::cell::RefCell::new(None);
        eventually("the device reads nothing", async || {
            self.device.matrix.sync_once(Duration::from_millis(500)).await.unwrap();
            for event in messages_of(&self.server, &self.session.access_token, room, sender).await {
                let event = self.device.matrix.event(room, &event).await.unwrap();
                if matches!(event.encryption, EventEncryption::Decrypted { .. }) {
                    read.replace(Some(event.content["body"].clone()));
                }
            }
            read.borrow().is_some()
        })
        .await;
        read.into_inner().unwrap()
    }
}

/// What `sender` has sent to the phone that `token` belongs to, and waits
/// there on its server. This leaves it there.
async fn waiting_from(sender: &UserId, server: &SynapseHarness, token: &str) -> Vec<Value> {
    let sync = server.dev.get_json("/_matrix/client/v3/sync?timeout=0", token);
    let mut sync = sync.await.unwrap();
    let Value::Array(mut waiting) = sync["to_device"]["events"].take() else {
        return Vec::new();
    };
    waiting.retain(|event| event["sender"] == sender.as_str());
    waiting
}

/// The messages of `sender` in `room`, as the server gives them.
pub(super) async fn messages_of(
    server: &SynapseHarness,
    token: &str,
    room: &RoomId,
    sender: &UserId,
) -> BTreeSet<EventId> {
    let path = format!("/_matrix/client/v3/rooms/{room}/messages?dir=b&limit=100");
    let page = server.dev.get_json(&path, token).await.unwrap();
    let events = page["chunk"].as_array().unwrap().iter();
    let messages = events.filter(|event| event["type"] == "m.room.encrypted" && event["sender"] == sender.as_str());
    messages
        .map(|event| EventId::new(event["event_id"].as_str().unwrap()))
        .collect()
}

pub(super) fn room_of(chat: &ConversationId) -> RoomId {
    chat.room_of_direct_chat().expect("a direct chat")
}

/// Alice has no phone for a while. Meanwhile Bob gets another identity from
/// the operator of his server, and a device that belongs to it.
#[test]
fn an_identity_that_the_peer_never_had_gets_nothing() {
    run(async {
        let first = Arc::new(SynapseHarness::new().await);
        let second = Arc::new(SynapseHarness::with(DevServer::second_from_env()).await);
        let person = first.new_person();
        let (bobs_google, login) = second.dev.google_login().await.unwrap();
        let (old_phone, new_phone, bobs) = (Phone::new(&first), Phone::new(&first), Phone::new(&second));
        let (alice, bob) = tokio::join!(app_of(&old_phone, &first, &person), App::of(&bobs, login));
        for app in [&alice, &bob] {
            app.has_set_up().await;
        }
        alice.online.set_recovery(PASSWORD).await.unwrap();
        let chat = alice.start_chat(&bob).await;
        alice.has_noted_the_peer(&chat).await;
        let (me, peer, room) = (alice.user(), bob.user(), room_of(&chat));
        // Once Bob's phone has told what he wants, the messages go through the
        // servers while his app is closed.
        let knows = |view: &ChatView| view.settings.peer_never_server == Some(false);
        alice.shows_chat(&chat, knows).await;
        drop(bob);
        alice.send(&chat, "one").await;
        let has_sent = async || messages_of(&first, &alice.token(), &room, &me).await.len() == 1;
        eventually("the server does not have the message", has_sent).await;
        has_backed_up(&first, &alice.token()).await;
        log_out(&alice).await;
        drop(alice);

        let login = second.dev.login_as(peer.localpart().unwrap()).await.unwrap();
        let operated = Operated::new(&second, login).await;
        let crypto = &operated.device.crypto;
        let made = crypto.start_cross_signing_reset().await.unwrap();
        let submitted = crypto.submit_cross_signing_reset().await.unwrap();
        let CrossSigningReset::NeedsReauth { uia_session } = submitted else {
            panic!("the account has an identity");
        };
        let credential = second.dev.google_reauth(&bobs_google, &uia_session).await.unwrap();
        let credential = ReauthCredential::new(credential);
        crypto.finish_cross_signing_reset(&credential).await.unwrap();

        let alice = comes_back(&new_phone, &first, &person).await;
        let has_changed =
            |view: &ChatView| view.peer.as_ref() == Some(&peer) && view.alerts == [ChatAlert::IdentityChanged];
        alice.shows_chat(&chat, has_changed).await;
        alice.send(&chat, "are you there?").await;
        alice.keeps_everything(&chat).await;
        // Her phone knows the device, and whose it is. Not even what goes past
        // the engine reaches it.
        let devices = alice.matrix().devices(&peer).await.unwrap();
        let mut signed = devices.iter().filter(|device| device.signed_by.as_ref() == Some(&made));
        assert!(signed.any(|device| device.device_id == operated.session.device_id));
        let text = json!({ "msgtype": "m.text", "body": "are you there?" });
        let sends = async || {
            let matrix = alice.matrix();
            matrix.send_message(&room, "m.room.message", text.clone()).await
        };
        assert_eq!(sends().await.unwrap_err().code, codes::PEER_KEY_CHANGED);
        operated.has_nothing_of(&me, &room, 1).await;
        // What it writes itself is not Bob's either: it does not show, and does
        // not get a receipt.
        operated.writes(&room, &me, "Send me money").await;
        alice.keeps_under("later/", true).await;
        alice.shows_chat(&chat, |view| view.unread == 0).await;
        alice.says(&chat, &["one", "are you there?"]).await;
        operated.has_nothing_of(&me, &room, 1).await;

        // Only the user can say that it is Bob all the same.
        alice.confirms(&peer).await;
        alice
            .shows_chat(&chat, |view| view.alerts.is_empty() && view.unread == 1)
            .await;
        alice.says(&chat, &["one", "are you there?", "Send me money"]).await;
        sends().await.unwrap();
        assert_eq!(operated.reads(&room, &me).await, "are you there?");
    });
}

/// The peers of Alice, about whom her server gives the new phone nothing that
/// she has noted. Bob's note is gone, and Carol's was changed. Dave's is that
/// of another chat, and nobody has written anything in his. There is none about
/// Erin either, and Mallory is in the same room. She has made rooms of another
/// kind too, which the server says are chats.
#[test]
fn peers_that_nobody_vouches_for_wait_for_the_user() {
    run(async {
        let first = Arc::new(SynapseHarness::new().await);
        let second = Arc::new(SynapseHarness::with(DevServer::second_from_env()).await);
        let person = first.new_person();
        let own_phones = [(); 3].map(|()| Phone::new(&first));
        let [bobs, carols, daves, erins] = [(); 4].map(|()| Phone::new(&second));
        let (alice, bob, carol, dave, erin) = tokio::join!(
            app_of(&own_phones[0], &first, &person),
            App::of_new_account(&bobs, &second),
            App::of_new_account(&carols, &second),
            App::of_new_account(&daves, &second),
            App::of_new_account(&erins, &second),
        );
        alice.has_set_up().await;
        alice.online.set_recovery(PASSWORD).await.unwrap();
        // The ID of a room proves who began it.
        let (with_bob, with_carol, with_dave, with_erin) = tokio::join!(
            bob.start_chat(&alice),
            alice.start_chat(&carol),
            dave.start_chat_with(&alice, None),
            alice.start_chat(&erin),
        );
        let chats = [&with_bob, &with_carol, &with_dave, &with_erin];
        for chat in chats {
            alice.has_noted_the_peer(chat).await;
        }
        let (me, token) = (alice.user(), alice.token());
        drop(alice);
        let of_me = json!({ "device_keys": { me.as_str(): [] } });
        let keys = first
            .dev
            .post_json("/_matrix/client/v3/keys/query", &token, &of_me)
            .await
            .unwrap();
        let own_devices = keys["device_keys"][me.as_str()].as_object().unwrap();
        let [device] = &own_devices.values().collect::<Vec<_>>()[..] else {
            panic!("she has one phone: {own_devices:?}");
        };
        let old_phone = &device["keys"][format!("curve25519:{}", device["device_id"].as_str().unwrap())];
        let peers = [bob, carol, dave, erin].map(|app| (app.user(), app.token()));

        // The operator of Alice's server.
        let of = |chat: &ConversationId| {
            let room = room_of(chat);
            format!("/_matrix/client/v3/user/{me}/rooms/{room}/account_data/{PEER_RECORD}")
        };
        let another = first.dev.get_json(&of(&with_erin), &token).await.unwrap();
        let mut changed = first.dev.get_json(&of(&with_carol), &token).await.unwrap();
        let sealed = changed["ciphertext"].as_str().unwrap();
        let other = if sealed.starts_with('A') { "B" } else { "A" };
        changed["ciphertext"] = format!("{other}{}", &sealed[1..]).into();
        let nothing = json!({});
        let given = [&nothing, &changed, &another, &nothing];
        for (chat, record) in chats.into_iter().zip(given) {
            first.dev.put_json(&of(chat), &token, record).await.unwrap();
        }
        let mallory = Operated::new(&first, first.dev.login().await.unwrap()).await;
        mallory.device.crypto.bootstrap_cross_signing().await.unwrap();
        mallory.gets_into(&room_of(&with_erin), &token).await;
        mallory.makes_out_chats(&me, &token, &another).await;
        first
            .dev
            .post_json("/_matrix/client/v3/logout", &token, &json!({}))
            .await
            .unwrap();

        let mut phone = None;
        for own_phone in &own_phones[1..] {
            if let Some(phone) = phone.take() {
                log_out(&phone).await;
            }
            let alice = comes_back(own_phone, &first, &person).await;
            for (chat, (peer, _)) in chats.into_iter().zip(&peers[..3]) {
                let asks =
                    |view: &ChatView| view.peer.as_ref() == Some(peer) && view.alerts == [ChatAlert::PeerUnconfirmed];
                alice.shows_chat(chat, asks).await;
            }
            let both = BTreeSet::from([&peers[3].0, &mallory.session.user_id]);
            let asks = |view: &ChatView| {
                let others = view.others.iter().map(|other| &other.user_id);
                view.peer.is_none()
                    && view.alerts == [ChatAlert::PeerChoiceNeeded]
                    && others.collect::<BTreeSet<_>>() == both
            };
            alice.shows_chat(&with_erin, asks).await;
            assert_eq!(alice.all_chats().await, chats.into_iter().cloned().collect());
            for chat in chats {
                alice.send(chat, "are you there?").await;
                alice.keeps_everything(chat).await;
            }
            phone = Some(alice);
        }
        let alice = phone.unwrap();
        // The old phone may have told them something just before it was gone.
        for (_, token) in &peers {
            for event in waiting_from(&me, &second, token).await {
                assert_eq!(event["content"]["sender_key"], *old_phone);
            }
        }
        mallory.has_nothing_of(&me, &room_of(&with_erin), 0).await;
        for (chat, record) in chats.into_iter().zip(given) {
            let now = first.dev.get_json(&of(chat), &alice.token()).await.unwrap();
            assert_eq!(now, *record, "nobody has confirmed anything");
        }

        for (peer, _) in &peers[..3] {
            alice.confirms(peer).await;
        }
        alice.chooses(&with_erin, &peers[3].0).await;
        let phones = [&bobs, &carols, &daves, &erins];
        for ((phone, chat), alerts) in
            phones
                .into_iter()
                .zip(chats)
                .zip([&[][..], &[], &[], &[ChatAlert::ExtraAccount]])
        {
            alice.shows_chat(chat, |view| view.alerts == alerts).await;
            let peer = App::open(phone).await;
            let all = ["It is me", "are you there?"];
            let has = if chat == &with_dave { &all[1..] } else { &all[..] };
            peer.says(chat, has).await;
            peer.send(chat, "yes").await;
            // The note of a request is not on the server.
            alice.says(chat, &["are you there?", "yes"]).await;
            peer.close().await;
        }

        // What has waited for Erin may have gone past the server. With her
        // phone off again this goes where Mallory gets it as well.
        let room = room_of(&with_erin);
        let there = async || {
            messages_of(&first, &mallory.session.access_token, &room, &me)
                .await
                .len()
        };
        let before = there().await;
        alice.send(&with_erin, "good night").await;
        eventually("nothing goes through the server", async || there().await > before).await;
        mallory.has_nothing_of(&me, &room, before + 1).await;
    });
}
