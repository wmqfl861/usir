// SPDX-License-Identifier: AGPL-3.0-only

//! The private chats, from what the app calls to what it shows of them.

use std::slice::from_ref;

use serde_json::{Map, Value};
use usir_dm::codes;
use usir_dm::engine::NEVER_SERVER;
use usir_types::archive::{Archive, Mutation};
use usir_types::{CommunityRef, ConversationId, UserId, UsirError};

use super::*;
use crate::api::app::{Notice, NoticeKind};
use crate::api::chats::{
    BlockedAccount, ChatListDiff, ChatPreview, ChatRequest, ChatSettings, ChatState, ChatSummary, ChatTarget, ChatsApi,
    MessagePath, NewChat, PreviewKind,
};
use crate::api::security::{ContactRef, SecurityApi};
use crate::chats;
use crate::notices::notices;

const ALICE: &str = "alice@mail.test";
const BOB: &str = "bob@mail.test";

/// The list as the app keeps it.
fn kept(mut list: Option<Vec<ChatSummary>>, batch: Vec<ChatListDiff>) -> Vec<ChatSummary> {
    assert!(!batch.is_empty());
    for change in batch {
        match (change, &mut list) {
            (ChatListDiff::Reset { items }, _) => list = Some(items),
            (_, None) => panic!("the first change is not the whole list"),
            (ChatListDiff::Insert { index, item }, Some(list)) => list.insert(index as usize, item),
            (ChatListDiff::Update { index, item }, Some(list)) => list[index as usize] = item,
            (ChatListDiff::Remove { index }, Some(list)) => drop(list.remove(index as usize)),
        }
    }
    list.unwrap()
}

impl Phone {
    /// Logs in as the owner of `address`, who can be written to from then on.
    pub(crate) async fn chats_as(&self, world: &World, address: &str) -> String {
        let (_, user) = self.log_in(world, address).await;
        let set_up = self
            .core
            .online
            .with(|modules| async move { modules.identity.set_up().await });
        set_up.await.unwrap();
        user.unwrap()
    }

    pub(crate) fn chats(&self) -> ChatsApi {
        ChatsApi::new(self.core.clone())
    }

    pub(crate) fn list(&self) -> Screen<Vec<ChatSummary>> {
        let lists = chats::list(&self.core).scan(None, |list, batch| {
            *list = Some(kept(list.take(), batch));
            std::future::ready(list.clone())
        });
        Screen::of(lists.boxed())
    }

    fn blocked(&self) -> Screen<Vec<BlockedAccount>> {
        Screen::of(chats::blocked(&self.core))
    }

    pub(crate) fn settings(&self, chat: &str) -> Screen<ChatSettings> {
        Screen::of(chats::settings(&self.core, chat.to_owned()))
    }

    pub(crate) async fn send(&self, chat: &str, body: &str) {
        let content = Map::from_iter([("msgtype", "m.text"), ("body", body)].map(|(k, v)| (k.to_owned(), v.into())));
        let chat = ConversationId::new(chat);
        let sent = self
            .core
            .online
            .with(|modules| async move { modules.chats.send(&chat, content, None).await });
        sent.await.unwrap();
    }

    /// Creates a community, or joins `community`, under that nickname.
    pub(crate) async fn is_in_community(&self, community: Option<&CommunityRef>, nickname: &str) -> CommunityRef {
        let done = self.core.online.with(|modules| async move {
            let engine = modules.communities.engine().await;
            let (community, mut updates) = match community {
                Some(community) => (community.clone(), engine.join(community.clone()).await?),
                None => engine.create(book_club()).await?,
            };
            updates.extend(engine.set_nickname(&community.space_id, Some(nickname)).await?);
            modules.communities.tell(updates);
            Ok(community)
        });
        done.await.unwrap()
    }

    /// What the member list of `community` has for the one with that nickname,
    /// once it has them.
    pub(crate) async fn member(&self, community: &CommunityRef, nickname: &str) -> ChatTarget {
        for _ in 0..2000 {
            let space = community.space_id.clone();
            let members = self
                .core
                .online
                .with(|modules| async move { Ok(modules.communities.engine().await.members(&space).unwrap()) });
            let mut members = members.await.unwrap().into_iter();
            if let Some(member) = members.find(|member| member.display_name.as_deref() == Some(nickname)) {
                return ChatTarget::Member {
                    community_id: community.id(),
                    member_id: member.handle,
                };
            }
            SystemClock.sleep(Duration::from_millis(5)).await;
        }
        panic!("{nickname} is not in the list");
    }
}

fn book_club() -> server_api::NewCommunity {
    server_api::NewCommunity {
        name: "Book club".to_owned(),
        description: None,
        avatar: None,
        join_mode: JoinMode::Open,
        retention_days: None,
    }
}

pub(crate) fn by_id(user: &str) -> ChatTarget {
    ChatTarget::User {
        user_id: user.to_owned(),
    }
}

pub(crate) fn request(target: ChatTarget, note: &str) -> NewChat {
    NewChat {
        target,
        note: Some(note.to_owned()),
        note_via_server_confirmed: false,
    }
}

fn kind_and_code<T>(result: Result<T, UsirError>) -> (ErrorKind, String) {
    let error = result.err().expect("an error");
    (error.kind, error.code)
}

#[tokio::test]
async fn a_request_becomes_a_chat_on_both_phones() {
    let world = World::new();
    let (alice, bob) = (world.phone().await, world.phone().await);
    let (mut alices, mut bobs) = (alice.list(), bob.list());
    assert_eq!(alices.shows(|_| true).await, []);
    let api = alice.chats();
    let refused = api.start_chat(request(by_id("@bob:fake.usir.test"), "Hello")).await;
    assert_eq!(refused.unwrap_err(), UsirError::no_session());
    let (a, b) = (alice.chats_as(&world, ALICE).await, bob.chats_as(&world, BOB).await);
    world.matrix.set_global_name(&UserId::new(&a), Some("Alice")).unwrap();

    let chat = alice.chats().start_chat(request(by_id(&b), "Hello")).await.unwrap();
    let asked = ChatSummary {
        chat_id: chat.clone(),
        peer_name: None,
        peer_user_id: Some(b.clone()),
        state: ChatState::Requested,
        ended: None,
        request: Some(ChatRequest {
            note: Some("Hello".to_owned()),
            source_community_id: None,
            sent_at_ms: world.clock.now().as_millis(),
        }),
        last_message: None,
        unread_count: 0,
        muted: false,
        blocked: false,
        alerts: Vec::new(),
    };
    assert_eq!(alices.shows(|list| !list.is_empty()).await, from_ref(&asked));
    let came = ChatSummary {
        peer_name: Some("Alice".to_owned()),
        peer_user_id: Some(a.clone()),
        state: ChatState::Incoming,
        ..asked.clone()
    };
    assert_eq!(bobs.shows(|list| !list.is_empty()).await, from_ref(&came));
    // Asking again gives the same chat.
    let again = alice.chats().start_chat(request(by_id(&b), "Hello again")).await;
    assert_eq!(again.unwrap(), chat);
    let wrong = alice.chats().accept_request(chat.clone(), false).await;
    assert_eq!(
        kind_and_code(wrong),
        (ErrorKind::Conflict, codes::WRONG_STATE.to_owned())
    );

    // The note is the first message then.
    bob.chats().accept_request(chat.clone(), false).await.unwrap();
    let note = |outgoing| {
        Some(ChatPreview {
            kind: PreviewKind::Text,
            text: Some("Hello".to_owned()),
            outgoing,
            sent_at_ms: asked.request.as_ref().unwrap().sent_at_ms,
            path: Some(MessagePath::Server),
        })
    };
    let is_active = |list: &Vec<ChatSummary>| list[0].state == ChatState::Active;
    let opened = |chat: &ChatSummary, outgoing| ChatSummary {
        state: ChatState::Active,
        request: None,
        last_message: note(outgoing),
        ..chat.clone()
    };
    assert_eq!(alices.shows(is_active).await, [opened(&asked, true)]);
    assert_eq!(bobs.shows(is_active).await, [opened(&came, false)]);

    alice.send(&chat, "How are you?").await;
    let alices_waits = alices.shows(|list| list[0].last_message != note(true)).await;
    let preview = alices_waits[0].last_message.clone().unwrap();
    assert_eq!(
        (preview.text.as_deref(), preview.outgoing),
        (Some("How are you?"), true)
    );
    let comes = bobs.shows(|list| list[0].unread_count == 1);
    let there = world.meanwhile(Duration::from_millis(100), comes).await;
    let preview = there[0].last_message.clone().unwrap();
    assert_eq!(
        (preview.text.as_deref(), preview.outgoing),
        (Some("How are you?"), false)
    );
    assert!(preview.path.is_some());

    // Who leaves has it no more, and the other one sees that.
    bob.chats().delete_chat(chat.clone()).await.unwrap();
    bobs.shows(Vec::is_empty).await;
    let gone = bob.chats().delete_chat(chat.clone()).await;
    assert_eq!(kind_and_code(gone).0, ErrorKind::NotFound);
    alices.shows(|list| list[0].state == ChatState::PeerLeft).await;
}

#[tokio::test]
async fn what_waits_in_the_chats_is_among_the_notices() {
    let world = World::new();
    let (alice, bob) = (world.phone().await, world.phone().await);
    let (mut hers, mut his) = (Screen::of(notices(&alice.core)), Screen::of(notices(&bob.core)));
    alice.chats_as(&world, ALICE).await;
    let b = bob.chats_as(&world, BOB).await;
    assert_eq!(his.shows(|_| true).await, []);
    let asked_at = world.clock.now().as_millis();
    let chat = alice.chats().start_chat(request(by_id(&b), "Hello")).await.unwrap();
    let there = his.shows(|notices| !notices.is_empty()).await;
    let request = Notice {
        id: format!("request/{chat}"),
        kind: NoticeKind::DmRequest,
        subject_id: chat.clone(),
        created_at_ms: asked_at,
    };
    assert_eq!(there, [request]);
    bob.chats().accept_request(chat.clone(), false).await.unwrap();
    his.shows(Vec::is_empty).await;

    // Another identity is shown for him. Alice has to say that it is him.
    let (user, contact) = (UserId::new(b), ContactRef::Chat { chat_id: chat.clone() });
    let security = SecurityApi::new(alice.core.clone());
    let mut shown = async || {
        let there = hers.shows(|notices| !notices.is_empty()).await;
        there
            .into_iter()
            .map(|notice| (notice.kind, notice.subject_id))
            .collect::<Vec<_>>()
    };
    world.matrix.replace_identity(&user).unwrap();
    assert_eq!(shown().await, [(NoticeKind::IdentityChanged, chat.clone())]);
    let seen = security.contact_identity(contact.clone(), None).await.unwrap();
    security.confirm_contact(contact, seen.shown.unwrap()).await.unwrap();
    hers.shows(Vec::is_empty).await;
    // Without a login she could not.
    world.matrix.replace_identity(&user).unwrap();
    hers.shows(|notices| !notices.is_empty()).await;
    alice.auth.log_out(true).await.unwrap();
    hers.shows(Vec::is_empty).await;
}

#[tokio::test]
async fn a_declined_request_is_gone_on_one_side() {
    let world = World::new();
    let (alice, bob) = (world.phone().await, world.phone().await);
    alice.chats_as(&world, ALICE).await;
    let b = bob.chats_as(&world, BOB).await;
    let chat = alice.chats().start_chat(request(by_id(&b), "Hello")).await.unwrap();
    let mut bobs = bob.list();
    bobs.shows(|list| !list.is_empty()).await;
    bob.chats().decline_request(chat.clone()).await.unwrap();
    bobs.shows(Vec::is_empty).await;
    let mut alices = alice.list();
    let shown = alices.shows(|list| list[0].state == ChatState::Declined).await;
    assert_eq!(shown[0].request.as_ref().unwrap().note.as_deref(), Some("Hello"));
    let nudge = alice.chats().nudge(chat).await;
    assert_eq!(
        kind_and_code(nudge),
        (ErrorKind::Conflict, codes::WRONG_STATE.to_owned())
    );
}

#[tokio::test]
async fn the_settings_of_a_chat_follow_each_other() {
    let world = World::new();
    let (alice, bob) = (world.phone().await, world.phone().await);
    alice.chats_as(&world, ALICE).await;
    let b = bob.chats_as(&world, BOB).await;
    assert_eq!(alice.settings("dm/!nowhere").ends().await, None);
    let chat = alice.chats().start_chat(request(by_id(&b), "Hello")).await.unwrap();
    let mut settings = alice.settings(&chat);
    let at_first = ChatSettings {
        never_server: None,
        hide_ip: None,
        never_server_on: false,
        hide_ip_on: false,
        relay_available: true,
    };
    assert_eq!(settings.shows(|_| true).await, at_first);

    // The default, and what this chat has of its own.
    let is_on = |on| Mutation::SetSetting {
        key: NEVER_SERVER.to_owned(),
        value: Some(Value::Bool(on)),
    };
    let archive = alice.core.account.state().archive.unwrap();
    archive.commit(vec![is_on(true)]).await.unwrap();
    let by_default = ChatSettings {
        never_server_on: true,
        ..at_first.clone()
    };
    assert_eq!(settings.shows(|now| now.never_server_on).await, by_default);
    let api = alice.chats();
    api.set_never_server(chat.clone(), Some(false)).await.unwrap();
    let own = ChatSettings {
        never_server: Some(false),
        never_server_on: false,
        ..by_default
    };
    assert_eq!(settings.shows(|now| !now.never_server_on).await, own);
    api.set_hide_ip(chat.clone(), Some(true)).await.unwrap();
    assert!(settings.shows(|now| now.hide_ip_on).await.hide_ip == Some(true));
    api.set_hide_ip(chat.clone(), None).await.unwrap();
    settings.shows(|now| !now.hide_ip_on && now.hide_ip.is_none()).await;

    // The server has no relay any more.
    world.server.set_info(|info| info.relay_available = false);
    let changes = settings.shows(|now| !now.relay_available);
    let now = world.meanwhile(Duration::from_secs(1), changes).await;
    assert_eq!(
        now,
        ChatSettings {
            relay_available: false,
            ..own
        }
    );
    let refused = api.set_hide_ip(chat.clone(), Some(true)).await;
    assert_eq!(
        kind_and_code(refused),
        (ErrorKind::Forbidden, codes::NO_RELAY.to_owned())
    );

    api.delete_chat(chat.clone()).await.unwrap();
    assert!(settings.ends().await.is_some());
    assert_eq!(alice.settings(&chat).ends().await, None);
}

#[tokio::test]
async fn whom_the_user_blocked_is_listed() {
    let world = World::new();
    let (alice, bob) = (world.phone().await, world.phone().await);
    let a = alice.chats_as(&world, ALICE).await;
    let b = bob.chats_as(&world, BOB).await;
    world.matrix.set_global_name(&UserId::new(&b), Some("Bob")).unwrap();
    let chat = bob.chats().start_chat(request(by_id(&a), "Hello")).await.unwrap();
    let (mut list, mut blocked) = (alice.list(), alice.blocked());
    list.shows(|list| !list.is_empty()).await;
    assert_eq!(blocked.shows(|_| true).await, []);

    let api = alice.chats();
    api.block_peer(chat.clone()).await.unwrap();
    assert!(list.shows(|list| list[0].blocked).await[0].state == ChatState::Incoming);
    let entry = blocked.shows(|list| list.len() == 1).await.remove(0);
    let expected = BlockedAccount {
        block_id: entry.block_id.clone(),
        name: Some("Bob".to_owned()),
        user_id: Some(b.clone()),
    };
    assert_eq!(entry, expected);
    let refused = api.accept_request(chat.clone(), false).await;
    assert_eq!(
        kind_and_code(refused),
        (ErrorKind::Conflict, codes::PEER_BLOCKED.to_owned())
    );
    api.unblock_peer(chat.clone()).await.unwrap();
    blocked.shows(Vec::is_empty).await;
    list.shows(|list| !list[0].blocked).await;

    // One that there is no chat with.
    let carol = "@carol:fake.usir.test";
    api.block_account(by_id(carol)).await.unwrap();
    let entry = blocked.shows(|list| list.len() == 1).await.remove(0);
    assert_eq!((entry.name, entry.user_id.as_deref()), (None, Some(carol)));
    for _ in 0..2 {
        api.unblock_account(entry.block_id.clone()).await.unwrap();
        blocked.shows(Vec::is_empty).await;
    }
    for nobody in [by_id(&a), by_id("carol")] {
        let refused = api.block_account(nobody).await;
        assert_eq!(kind_and_code(refused).0, ErrorKind::InvalidInput);
    }
    let refused = api.block_peer("dm/!nowhere".to_owned()).await;
    assert_eq!(kind_and_code(refused).0, ErrorKind::NotFound);
}

/// Whoever is only known from a member list keeps the account ID for
/// themselves.
#[tokio::test]
async fn members_of_a_community_write_to_each_other() {
    let world = World::new();
    let (alice, bob) = (world.phone().await, world.phone().await);
    let a = alice.chats_as(&world, ALICE).await;
    let b = bob.chats_as(&world, BOB).await;
    world.matrix.set_global_name(&UserId::new(&b), Some("Bob")).unwrap();
    let community = alice.is_in_community(None, "Queen").await;
    bob.is_in_community(Some(&community), "Knight").await;
    let queen = bob.member(&community, "Queen").await;
    // Her phone confirms that he is a member, too.
    let knight = alice.member(&community, "Knight").await;

    let chat = bob.chats().start_chat(request(queen.clone(), "Hello")).await.unwrap();
    let (mut alices, mut bobs) = (alice.list(), bob.list());
    for (list, name) in [(&mut bobs, "Queen"), (&mut alices, "Knight")] {
        let shown = list.shows(|list| !list.is_empty()).await.remove(0);
        assert_eq!((shown.peer_name.as_deref(), shown.peer_user_id), (Some(name), None));
        assert_eq!(shown.request.unwrap().source_community_id, Some(community.id()));
    }
    // Nor does the list of the blocked ones show it.
    let (api, mut blocked) = (alice.chats(), alice.blocked());
    for from_the_members in [false, true] {
        let blocks = match from_the_members {
            true => api.block_account(knight.clone()).await,
            false => api.block_peer(chat.clone()).await,
        };
        blocks.unwrap();
        let entry = blocked.shows(|list| !list.is_empty()).await.remove(0);
        assert_eq!((entry.name.as_deref(), entry.user_id), (Some("Knight"), None));
        api.unblock_account(entry.block_id).await.unwrap();
        blocked.shows(Vec::is_empty).await;
    }

    api.accept_request(chat, false).await.unwrap();
    for (list, name, user) in [(&mut bobs, None, a), (&mut alices, Some("Bob"), b)] {
        let shown = list.shows(|list| list[0].state == ChatState::Active).await.remove(0);
        assert_eq!((shown.peer_name.as_deref(), shown.peer_user_id), (name, Some(user)));
    }

    let nobody = ChatTarget::Member {
        community_id: community.id(),
        member_id: "nobody".to_owned(),
    };
    let nowhere = ChatTarget::Member {
        community_id: "nowhere".to_owned(),
        member_id: "nobody".to_owned(),
    };
    for (target, kind) in [(nobody, ErrorKind::NotFound), (nowhere, ErrorKind::InvalidInput)] {
        let refused = bob.chats().start_chat(request(target.clone(), "Hello")).await;
        assert_eq!(kind_and_code(refused).0, kind);
        assert_eq!(kind_and_code(bob.chats().block_account(target).await).0, kind);
    }
}

#[tokio::test]
async fn the_list_stays_after_the_login() {
    let world = World::new();
    let (alice, bob) = (world.phone().await, world.phone().await);
    alice.chats_as(&world, ALICE).await;
    let b = bob.chats_as(&world, BOB).await;
    let chat = alice.chats().start_chat(request(by_id(&b), "Hello")).await.unwrap();
    let mut list = alice.list();
    let shown = list.shows(|list| !list.is_empty()).await;

    alice.auth.log_out(true).await.unwrap();
    assert_eq!(alice.list().shows(|_| true).await, shown);
    assert!(alice.settings(&chat).shows(|_| true).await.hide_ip.is_none());
    let refused = alice.chats().nudge(chat.clone()).await;
    assert_eq!(refused.unwrap_err(), UsirError::no_session());
    assert_eq!(list.shows(|_| true).await, shown);

    let settings = alice.settings(&chat);
    alice.auth.log_out(false).await.unwrap();
    list.shows(Vec::is_empty).await;
    settings.ends().await;
    // And whatever comes next.
    alice.chats_as(&world, ALICE).await;
    assert_eq!(list.shows(|_| true).await, []);
}
