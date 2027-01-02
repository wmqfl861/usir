// SPDX-License-Identifier: AGPL-3.0-only

//! The channels from what the app calls to what it shows, with messages that
//! a test puts into the archive.

use serde_json::json;
use usir_community::HistoryAccess;
use usir_community::Role;
use usir_community::view::{SettingsView, SinceJoinedReason};
use usir_testkit::clock::ManualClock;
use usir_types::archive::{ConversationKind, ConversationRecord, Doubt, Marks, Mutation, RecalledBy, Unreadable};
use usir_types::error::codes::{INVALID_INPUT, NO_SESSION, NOT_FOUND, UNSUPPORTED};
use usir_types::{JoinMode, MatrixGateway, Timestamp};

use super::*;
use crate::api::chats::PreviewKind;
use crate::api::communities::{CommunitiesApi, NewCommunity};
use crate::api::community::{
    ChannelAccess as Access, Community, CommunityChange, CommunityState as State, CommunityView as Page,
    JoinMode as Join,
};
use crate::api::conversation::{
    NewContent, NewMessage, QuotedMessage, UnprovenReason, UnreadableReason, UnvouchedReason,
};
use crate::conversation::tests::Pane;
use crate::session::tests::{Phone as TestPhone, Screen, World};

mod files;
mod flows;

/// An app with somebody logged in.
struct App {
    phone: TestPhone,
    user: UserId,
    api: CommunitiesApi,
}

impl App {
    async fn of(world: &World, name: &str) -> Self {
        let phone = world.phone().await;
        let (_, user) = phone.log_in(world, &format!("{name}@mail.test")).await;
        let app = Self {
            api: CommunitiesApi::new(phone.core.clone()),
            user: UserId::new(user.unwrap()),
            phone,
        };
        // As the app does when somebody logs in for the first time.
        let login = app.phone.core.account.state().login.unwrap();
        login.device.crypto.bootstrap_cross_signing().await.unwrap();
        app
    }

    /// Creates a community, whose ID this gives.
    async fn creates(&self, name: &str) -> String {
        self.creates_for(name, Join::Approval).await
    }

    async fn creates_for(&self, name: &str, join_mode: Join) -> String {
        let new = NewCommunity {
            name: name.to_owned(),
            description: None,
            join_mode,
            retention_days: None,
        };
        self.api.create_community(new).await.unwrap()
    }

    /// Is let in by `admin` and has that nickname there.
    async fn joins(&self, admin: &Self, id: &str, nickname: &str) {
        self.api.apply_to_community(id.to_owned(), None).await.unwrap();
        let hers = admin.opens(id).await;
        Screen::of(hers.shown()).shows(|page| page.applications > 0).await;
        let invites = hers.approve_application(self.user.to_string()).await.unwrap();
        invites.wait().await.unwrap();
        self.is_in(id, "general").await;
        let page = self.opens(id).await;
        page.set_nickname(Some(nickname.to_owned())).await.unwrap();
        // The phone writes it into the channel later. That is an event there
        // as well, which is not to come among the messages of a test.
        let (matrix, room) = (self.matrix(), self.channel(id, "general").await.place.room);
        let is_named = async || {
            let members = matrix.members(&room).await.unwrap();
            let mut names = members.iter().filter(|member| member.user_id == self.user);
            names.any(|member| member.display_name.as_deref() == Some(nickname))
        };
        while !is_named().await {
            tokio::task::yield_now().await;
        }
    }

    fn matrix(&self) -> Arc<dyn MatrixGateway> {
        self.phone.core.account.state().login.unwrap().device.matrix
    }

    async fn opens(&self, id: &str) -> Community {
        self.api.open_community(id.to_owned()).await.unwrap()
    }

    /// Waits until the user is in the channel `key`.
    async fn is_in(&self, id: &str, key: &str) {
        let is_in = |page: &Page| {
            let mut channels = page.channels.iter();
            channels.any(|channel| channel.key == key && matches!(channel.access, Access::Joined { .. }))
        };
        Screen::of(self.opens(id).await.shown()).shows(is_in).await;
    }

    /// Opens a channel once the user is in it.
    async fn channel(&self, id: &str, key: &str) -> Channel {
        self.is_in(id, key).await;
        let community = communities::named(id).unwrap();
        let opened = Channel::open(self.phone.core.clone(), community, key.to_owned()).await;
        opened.unwrap()
    }

    async fn archive(&self) -> Arc<SqlArchive> {
        let present = self.phone.core.online.present().await.unwrap();
        present.archive().unwrap().clone()
    }

    /// Has these in the archive, of which the user has seen all but the last
    /// `unread` of others.
    async fn has(&self, channel: &Channel, messages: Vec<MessageRecord>, unread: u32) {
        let id = &channel.place.id;
        let counts = |message: &&MessageRecord| channels::counts_as_unread(message, &self.user);
        let unseen = messages.iter().rev().filter(counts).take(unread as usize).last();
        let read = match (unseen, messages.last()) {
            (Some(first), _) => first.timestamp.as_millis() - 1,
            (None, last) => last.map_or(0, |last| last.timestamp.as_millis()),
        };
        let conversation = ConversationRecord {
            id: id.clone(),
            kind: ConversationKind::Channel,
            room_id: None,
            last_activity: Timestamp::from_millis(0),
            // Without it the phone would take all of them for seen as soon as
            // the next event of the channel comes, such as a nickname.
            data: json!({ "read": read }),
        };
        let mut all = vec![Mutation::PutConversation(conversation)];
        all.extend(messages.into_iter().map(Mutation::PutMessage));
        all.push(Mutation::SetUnread {
            conversation: id.clone(),
            count: unread,
        });
        self.archive().await.commit(all).await.unwrap();
    }
}

/// The message `$n` of a channel, sent at `n`.
fn message(channel: &Channel, n: i64, sender: &UserId, content: Value) -> MessageRecord {
    let event = EventId::new(format!("${n}"));
    MessageRecord {
        conversation: channel.place.id.clone(),
        id: MessageId::of_event(&event),
        sender: sender.clone(),
        timestamp: Timestamp::from_millis(n),
        event_id: Some(event),
        content,
    }
}

fn text(body: &str) -> Value {
    json!({ "msgtype": "m.text", "body": body })
}

/// Stands for messages that are missing.
fn gap() -> Value {
    json!({ "org.usir.local": { "gap": "g" } })
}

fn answer(to: i64, body: &str) -> Value {
    let mut content = text(body);
    content["m.relates_to"] = json!({ "m.in_reply_to": { "event_id": format!("${to}") } });
    content
}

fn says(body: &str) -> MessageContent {
    MessageContent::Text {
        text: body.to_owned(),
        mentions: Vec::new(),
    }
}

/// What the app hands over when the user writes that.
fn write(body: &str) -> NewMessage {
    NewMessage {
        content: NewContent::Text {
            text: body.to_owned(),
            mentions: Vec::new(),
        },
        reply_to: None,
    }
}

#[tokio::test]
async fn messages_show_with_who_wrote_them_and_what_the_user_may_do() {
    use MessageAction::{Delete, Forward, Quote as Answer, Recall, Report, SendNow};
    let world = World::new();
    let (alice, bob) = (App::of(&world, "alice").await, App::of(&world, "bob").await);
    let id = alice.creates("读书会").await;
    bob.joins(&alice, &id, "小波").await;
    let (hers, his) = (alice.channel(&id, "general").await, bob.channel(&id, "general").await);
    let mut taken_back = message(&hers, 3, &bob.user, text("Oh"));
    taken_back.recall(RecalledBy::Admin);
    let mut unsent = message(&hers, 5, &alice.user, answer(99, "Where?"));
    unsent.event_id = None;
    let mut unproven = message(&hers, 8, &bob.user, answer(2, "Fine"));
    assert!(unproven.mark_from_old_backup());
    let messages = vec![
        message(&hers, 0, &bob.user, gap()),
        message(&hers, 1, &bob.user, text("Hi")),
        message(&hers, 2, &alice.user, answer(1, "Hello")),
        taken_back,
        message(&hers, 4, &bob.user, answer(3, "Sorry")),
        unsent,
        message(&hers, 6, &bob.user, gap()),
        message(&hers, 7, &bob.user, json!({ "org.usir.note": { "type": "peer_left" } })),
        unproven,
        message(&hers, 9, &bob.user, answer(6, "What?")),
        message(&hers, 10, &bob.user, answer(7, "Who?")),
    ];
    alice.has(&hers, messages.clone(), 0).await;
    bob.has(&his, messages, 0).await;

    let mut pane = Pane::of(&hers, WindowStart::Latest).await;
    let named = |view: &MessageView| view.sender.as_ref().is_some_and(|sender| sender.name.is_some());
    let hi = pane.shows("$1", named).await;
    let bobs = hi.sender.clone().unwrap();
    assert_eq!(
        (bobs.name.as_deref(), bobs.role),
        (Some("小波"), Some(CommunityRole::Member))
    );
    let expected = MessageView {
        message_id: "$1".to_owned(),
        sender: Some(bobs.clone()),
        outgoing: false,
        sent_at_ms: 1,
        content: says("Hi"),
        quote: None,
        mentions_me: false,
        unproven: None,
        deleted_by_operator: false,
        sending: None,
        path: None,
        actions: vec![Answer, Forward, Delete, Report],
    };
    assert_eq!(hi, expected);

    let items = pane.items.shows(|items| items.len() == 9).await;
    let views: Vec<&MessageView> = items
        .iter()
        .filter_map(|item| match item {
            TimelineItem::Message { message } => Some(message),
            _ => None,
        })
        .collect();
    let [_, hello, gone, sorry, unsent, fine, what, who] = views[..] else {
        panic!("{items:?}");
    };
    let own = hello.sender.clone().unwrap();
    assert_eq!(
        (own.role, own.member_id != bobs.member_id),
        (Some(CommunityRole::Owner), true)
    );
    let quoted = |kind, text: Option<&str>| QuotedMessage {
        sender_name: Some("小波".to_owned()),
        outgoing: false,
        kind,
        text: text.map(str::to_owned),
    };
    let expected = MessageView {
        message_id: "$2".to_owned(),
        sender: Some(own),
        outgoing: true,
        sent_at_ms: 2,
        content: says("Hello"),
        quote: Some(Quote {
            message_id: "$1".to_owned(),
            quoted: Some(quoted(PreviewKind::Text, Some("Hi"))),
        }),
        sending: Some(SendState::Sent),
        actions: vec![Answer, Forward, Recall],
        ..expected
    };
    assert_eq!(*hello, expected);
    assert_eq!((gone.actions.len(), &gone.quote), (0, &None));
    let by = crate::api::conversation::RecalledBy::Admin;
    assert_eq!(gone.content, MessageContent::Recalled { by });
    let quote = Quote {
        message_id: "$3".to_owned(),
        quoted: Some(quoted(PreviewKind::Recalled, None)),
    };
    assert_eq!(sorry.quote, Some(quote));
    // The phone does not have what it answers, or that is no message.
    for (answer, to) in [(unsent, "$99"), (what, "$6"), (who, "$7")] {
        let quote = Quote {
            message_id: to.to_owned(),
            quoted: None,
        };
        assert_eq!(answer.quote, Some(quote));
    }
    let quote = Quote {
        message_id: "$2".to_owned(),
        quoted: Some(QuotedMessage {
            sender_name: hello.sender.as_ref().unwrap().name.clone(),
            outgoing: true,
            ..quoted(PreviewKind::Text, Some("Hello"))
        }),
    };
    assert_eq!(
        (&fine.quote, fine.unproven),
        (&Some(quote), Some(UnprovenReason::OldBackup))
    );
    // This phone has never tried to send it, so it came with a backup.
    let reason = WaitReason::FromBackup;
    assert_eq!(unsent.sending, Some(SendState::Waiting { reason }));
    assert_eq!(unsent.actions, [SendNow, Forward, Recall]);
    let gap = TimelineItem::Gap {
        id: "$6".to_owned(),
        state: GapState::Open,
    };
    assert_eq!(items[5], gap);
    // What is taken back is so in the answers as well.
    let mut hi = message(&hers, 1, &bob.user, text("Hi"));
    hi.recall(RecalledBy::Sender);
    alice.has(&hers, vec![hi], 0).await;
    let is_gone = |quote: &Quote| quote.quoted.as_ref().unwrap().kind == PreviewKind::Recalled;
    pane.shows("$2", |view| view.quote.as_ref().is_some_and(is_gone)).await;

    // To an ordinary member it is another one.
    let mut pane = Pane::of(&his, WindowStart::Latest).await;
    let own = pane.shows("$1", |_| true).await;
    assert_eq!((own.outgoing, own.actions), (true, vec![Answer, Forward, Recall]));
    let hello = pane.shows("$2", |_| true).await;
    assert_eq!((hello.outgoing, hello.actions), (false, vec![Answer, Forward, Report]));
}

/// Between the messages it says what the operator of the community's server
/// did to the members, and what the channel has become.
#[tokio::test]
async fn a_channel_says_what_happened_there() {
    use archive::TimelineNote::{Encrypted, Members, PeerLeft, Renamed};
    let world = World::new();
    let (alice, bob) = (App::of(&world, "alice").await, App::of(&world, "bob").await);
    let id = alice.creates("读书会").await;
    bob.joins(&alice, &id, "小波").await;
    let channel = alice.channel(&id, "general").await;
    let (nobody, service) = (UserId::new("@nobody:other.test"), UserId::new("@service:other.test"));
    let unknown: Vec<_> = (0..200).map(|n| UserId::new(format!("@{n}:other.test"))).collect();
    let line = |n: i64, note| {
        let (conversation, id) = (channel.place.id.clone(), MessageId::new(format!("note/{n}")));
        MessageRecord::of_note(conversation, id, service.clone(), Timestamp::from_millis(n), note)
    };
    let members = |users: &[&UserId], change| Members {
        users: users.iter().copied().cloned().collect(),
        change,
        by_operator: true,
    };
    // The place of the second is not when it happened.
    let marks = Marks {
        sent_at: Some(Timestamp::from_millis(1)),
        ..Marks::default()
    };
    let invited = members(&[&nobody, &bob.user, &alice.user], archive::MemberChange::Invited);
    let strangers: Vec<_> = unknown.iter().collect();
    let lines = vec![
        line(1, members(&[&bob.user], archive::MemberChange::Removed)),
        marked(line(2, invited), marks),
        line(3, members(&[&bob.user, &nobody], archive::MemberChange::Banned)),
        line(
            4,
            Renamed {
                name: "闲聊".to_owned(),
            },
        ),
        line(5, Encrypted),
        line(6, members(&strangers, archive::MemberChange::Invited)),
        // It names nobody, or belongs into a private chat.
        line(7, members(&[], archive::MemberChange::Removed)),
        line(8, PeerLeft),
    ];
    alice.has(&channel, lines, 0).await;

    let of_members = |name: Option<&str>, others, change| TimelineNote::Member {
        name: name.map(str::to_owned),
        others,
        change,
        by_operator: true,
    };
    let renamed = TimelineNote::ChannelRenamed {
        name: "闲聊".to_owned(),
    };
    let shown = [
        (1, 1, of_members(Some("小波"), 0, MemberChange::Removed)),
        (2, 1, of_members(Some("小波"), 2, MemberChange::Invited)),
        (3, 3, of_members(Some("小波"), 1, MemberChange::Banned)),
        (4, 4, renamed),
        (5, 5, TimelineNote::Encrypted),
        (6, 6, of_members(None, 199, MemberChange::Invited)),
    ];
    let shown = shown.map(|(n, at_ms, note)| TimelineItem::Note {
        id: format!("note/{n}"),
        at_ms,
        note,
    });
    let mut pane = Pane::of(&channel, WindowStart::Latest).await;
    let items = pane.items.shows(|items| items.first() == Some(&shown[0])).await;
    assert_eq!(items, shown);
}

/// Nobody writes there any more, or deletes what others wrote; all but the
/// muted can still take their own messages back.
#[tokio::test]
async fn while_a_community_is_being_closed_its_messages_can_only_go() {
    use MessageAction::{Delete, Forward, Quote as Answer, Recall, Report};
    let world = World::new();
    let (alice, bob) = (App::of(&world, "alice").await, App::of(&world, "bob").await);
    let id = alice.creates("读书会").await;
    bob.joins(&alice, &id, "小波").await;
    let (hers, his) = (alice.channel(&id, "general").await, bob.channel(&id, "general").await);
    let messages = vec![
        message(&hers, 1, &bob.user, text("Hi")),
        message(&hers, 2, &alice.user, text("Hello")),
    ];
    alice.has(&hers, messages.clone(), 0).await;
    bob.has(&his, messages, 0).await;
    let (mut her_state, mut his_state) = (Screen::of(hers.state()), Screen::of(his.state()));
    let mut to_her = Pane::of(&hers, WindowStart::Latest).await;
    let mut to_him = Pane::of(&his, WindowStart::Latest).await;
    to_her
        .shows("$1", |view| view.actions == [Answer, Forward, Delete, Report])
        .await;
    to_him
        .shows("$1", |view| view.actions == [Answer, Forward, Recall])
        .await;

    let space = communities::named(&id).unwrap().space_id;
    let dissolves = Timestamp::from_millis(1_798_070_400_000);
    world.server.close_community(&space, Some(dissolves)).unwrap();
    let is_closing = |state: &ConversationState| {
        let dissolves_at_ms = dissolves.as_millis();
        state.no_send == Some(NoSendReason::CommunityClosing { dissolves_at_ms }) && !state.may_mention_everyone
    };
    her_state.shows(is_closing).await;
    his_state.shows(is_closing).await;
    to_her.shows("$1", |view| view.actions == [Forward, Report]).await;
    to_her.shows("$2", |view| view.actions == [Forward, Recall]).await;
    to_him.shows("$1", |view| view.actions == [Forward, Recall]).await;
    to_him.shows("$2", |view| view.actions == [Forward, Report]).await;

    // The operator takes it back, and then does it again to one who is muted.
    world.server.close_community(&space, None).unwrap();
    her_state
        .shows(|state| state.no_send.is_none() && state.may_mention_everyone)
        .await;
    his_state.shows(|state| state.no_send.is_none()).await;
    to_her
        .shows("$1", |view| view.actions == [Answer, Forward, Delete, Report])
        .await;
    let mute = CommunityChange::Mute {
        user_id: bob.user.to_string(),
        until_ms: world.clock.now().as_millis() + 3_600_000,
    };
    let page = alice.opens(&id).await;
    // Which waits for the reconciler, and there is none here.
    tokio::spawn(async move { page.change(mute).await.map(drop) });
    to_him.shows("$1", |view| view.actions == [Forward]).await;
    world.server.close_community(&space, Some(dissolves)).unwrap();
    his_state.shows(is_closing).await;
    let mut to_him = Pane::of(&his, WindowStart::Latest).await;
    assert_eq!(to_him.shows("$1", |_| true).await.actions, [Forward]);
}

#[tokio::test]
async fn a_name_that_changes_does_so_everywhere() {
    let world = World::new();
    let (alice, bob) = (App::of(&world, "alice").await, App::of(&world, "bob").await);
    let id = alice.creates("读书会").await;
    bob.joins(&alice, &id, "小波").await;
    let hers = alice.channel(&id, "general").await;
    let messages = vec![
        message(&hers, 1, &bob.user, text("Hi")),
        message(&hers, 2, &alice.user, answer(1, "Hello")),
    ];
    alice.has(&hers, messages, 0).await;
    let mut pane = Pane::of(&hers, WindowStart::Latest).await;
    let named = |name: &'static str| {
        move |view: &MessageView| {
            view.sender
                .as_ref()
                .is_some_and(|sender| sender.name.as_deref() == Some(name))
        }
    };
    pane.shows("$1", named("小波")).await;
    let page = bob.opens(&id).await;
    page.set_nickname(Some("大波".to_owned())).await.unwrap();
    let hi = pane.shows("$1", named("大波")).await;
    pane.shows("$2", |view| {
        let quoted = view.quote.as_ref().and_then(|quote| quote.quoted.as_ref());
        quoted.is_some_and(|quoted| quoted.sender_name.as_deref() == Some("大波"))
    })
    .await;

    // Whoever is out of the community stays who they were.
    bob.api.leave_community(id.clone()).await.unwrap();
    let left = pane
        .shows("$1", |view| {
            view.sender.as_ref().is_some_and(|sender| sender.role.is_none())
        })
        .await;
    let sender = left.sender.unwrap();
    assert_eq!(sender.member_id, hi.sender.unwrap().member_id);
    assert_eq!(sender.name.as_deref(), Some("大波"));
}

/// Its page and those of its channels show the same, whichever the user
/// changes it on.
#[tokio::test]
async fn a_community_is_muted_with_all_its_channels() {
    let world = World::new();
    let alice = App::of(&world, "alice").await;
    let id = alice.creates_for("读书会", Join::Open).await;
    let (community, channel) = (alice.opens(&id).await, alice.channel(&id, "general").await);
    let (mut page, mut state) = (Screen::of(community.shown()), Screen::of(channel.state()));
    let mut shows = async |muted, mentions| {
        let mentions = Some(mentions);
        let mute = MuteState { muted, mentions };
        page.shows(|page| page.mute == Some(mute)).await;
        state.shows(|state| state.mute == mute).await;
    };
    shows(false, true).await;
    channel.set_muted(true).await.unwrap();
    shows(true, true).await;
    community.set_mention_alerts(false).await.unwrap();
    shows(true, false).await;
    // The choice stays for the next time.
    community.set_muted(false).await.unwrap();
    shows(false, false).await;
    channel.set_mention_alerts(true).await.unwrap();
    shows(false, true).await;

    // There is no such choice where the servers cannot read the messages.
    let id = alice.creates("读诗会").await;
    let (community, channel) = (alice.opens(&id).await, alice.channel(&id, "general").await);
    let (mut page, mut state) = (Screen::of(community.shown()), Screen::of(channel.state()));
    for muted in [false, true] {
        community.set_muted(muted).await.unwrap();
        let mute = MuteState { muted, mentions: None };
        page.shows(|page| page.mute == Some(mute)).await;
        state.shows(|state| state.mute == mute).await;
    }
    for refused in [
        community.set_mention_alerts(false).await,
        channel.set_mention_alerts(false).await,
    ] {
        assert_eq!(refused.unwrap_err().code, UNSUPPORTED);
    }

    // Nor for somebody who is not a member yet.
    let bob = App::of(&world, "bob").await;
    bob.api.apply_to_community(id.clone(), None).await.unwrap();
    let his = bob.opens(&id).await;
    let page = Screen::of(his.shown()).shows(|page| page.state == State::Applied).await;
    assert_eq!(page.mute, None);
    for refused in [his.set_muted(true).await, his.set_mention_alerts(true).await] {
        assert_eq!(refused.unwrap_err().code, codes::M_FORBIDDEN);
    }
}

#[tokio::test]
async fn a_channel_says_what_is_unread_and_who_is_meant() {
    let world = World::new();
    let (alice, bob) = (App::of(&world, "alice").await, App::of(&world, "bob").await);
    let id = alice.creates("读书会").await;
    bob.joins(&alice, &id, "小波").await;
    let his = bob.channel(&id, "general").await;
    let mut state = Screen::of(his.state());
    let nothing = state.shows(|_| true).await;
    let expected = ConversationState {
        no_send: None,
        unread: 0,
        unread_mentions: 0,
        mute: MuteState {
            muted: false,
            mentions: None,
        },
        may_mention_everyone: false,
        other_accounts: Vec::new(),
    };
    assert_eq!(nothing, expected);

    let to_bob = |body: &str, places: Value| {
        let mut content = text(body);
        content["m.mentions"] = json!({ "user_ids": [bob.user], "room": true });
        content["org.usir.mentions"] = json!({ "v": 1, "places": places });
        content
    };
    let him = json!({ "start": 0, "end": 3, "user_id": bob.user });
    let her = json!({ "start": 0, "end": 6, "user_id": alice.user });
    let everyone = json!({ "start": 4, "end": 7, "room": true });
    let mut to_her = text("@alice 早");
    to_her["m.mentions"] = json!({ "user_ids": [alice.user], "room": true });
    to_her["org.usir.mentions"] = json!({ "v": 1, "places": [her] });
    let messages = vec![
        message(&his, 1, &alice.user, to_bob("@小波 @全体", json!([him, everyone]))),
        message(&his, 2, &bob.user, to_her),
        message(&his, 3, &alice.user, text("在吗")),
        message(&his, 4, &alice.user, gap()),
        message(&his, 5, &alice.user, to_bob("@小波", json!([]))),
    ];
    bob.has(&his, messages, 2).await;
    let now = state
        .shows(|state| state.unread == 2 && state.unread_mentions == 1)
        .await;
    assert_eq!(
        now,
        ConversationState {
            unread: 2,
            unread_mentions: 1,
            ..expected.clone()
        }
    );

    let mut pane = Pane::of(&his, WindowStart::FirstMention).await;
    assert_eq!(pane.window.place().message_id.as_deref(), Some("$5"));
    assert_eq!(pane.window.place().first_unread.as_deref(), Some("$3"));
    let to_him = pane.shows("$1", |_| true).await;
    let MessageContent::Text { mentions, .. } = to_him.content else {
        panic!("a text");
    };
    let mention = |start, end, target| Mention { start, end, target };
    assert_eq!(
        mentions,
        [mention(0, 3, MentionTarget::Me), mention(4, 7, MentionTarget::Everyone)]
    );
    assert!(to_him.mentions_me);
    let to_her = pane.shows("$2", |_| true).await;
    let MessageContent::Text { mentions, .. } = to_her.content else {
        panic!("a text");
    };
    let member_id = to_him.sender.unwrap().member_id;
    assert_eq!(mentions, [mention(0, 6, MentionTarget::Member { member_id })]);
    // Nobody mentions themselves, and a member does not mention everyone.
    assert!(!to_her.mentions_me);
    let everyone = || to_bob("@全体", json!([{ "start": 0, "end": 3, "room": true }]));
    let from_them = vec![
        message(&his, 6, &bob.user, everyone()),
        message(&his, 7, &alice.user, everyone()),
    ];
    let hers = alice.channel(&id, "general").await;
    alice.has(&hers, from_them, 1).await;
    let mut her_state = Screen::of(hers.state());
    let now = her_state.shows(|state| state.unread == 1).await;
    assert_eq!((now.unread_mentions, now.may_mention_everyone), (0, true));
    let mut her_pane = Pane::of(&hers, WindowStart::Latest).await;
    for (id, shown) in [("$6", vec![]), ("$7", vec![mention(0, 3, MentionTarget::Everyone)])] {
        let view = her_pane.shows(id, |_| true).await;
        let MessageContent::Text { mentions, .. } = view.content else {
            panic!("a text");
        };
        assert_eq!((mentions, view.mentions_me), (shown, false));
    }

    // What is taken back mentions nobody.
    let mut taken_back = message(&his, 5, &alice.user, text(""));
    taken_back.recall(RecalledBy::Sender);
    bob.has(&his, vec![taken_back], 1).await;
    state
        .shows(|state| state.unread == 1 && state.unread_mentions == 0)
        .await;
    let gone = Mutation::DeleteConversation(his.place.id.clone());
    bob.archive().await.commit(vec![gone]).await.unwrap();
    state.shows(|state| *state == expected).await;
}

#[tokio::test]
async fn a_channel_stays_to_be_read() {
    let world = World::new();
    let (alice, bob) = (App::of(&world, "alice").await, App::of(&world, "bob").await);
    let id = alice.creates("读书会").await;
    bob.joins(&alice, &id, "小波").await;
    let his = bob.channel(&id, "general").await;
    let mut unsent = message(&his, 3, &bob.user, text("喂"));
    unsent.event_id = None;
    let messages = vec![
        message(&his, 1, &alice.user, answer(1, "Hi")),
        own(&his, 2, &bob.user, text("在")),
        unsent,
    ];
    bob.has(&his, messages, 1).await;
    let (mut state, mut pane) = (Screen::of(his.state()), Pane::of(&his, WindowStart::FirstUnread).await);
    let shown = pane.shows("$1", |view| view.actions.len() == 3).await;
    // The window hears of what happens by now.
    let page = bob.opens(&id).await;
    page.set_nickname(Some("大波".to_owned())).await.unwrap();
    let is_named = |view: &MessageView| view.sender.as_ref().unwrap().name.as_deref() == Some("大波");
    assert_eq!(pane.shows("own-2", is_named).await.actions.len(), 3);

    bob.api.leave_community(id.clone()).await.unwrap();
    // Nothing there waits to be read any more.
    let is_out = |state: &ConversationState| {
        let counts = (state.unread, state.unread_mentions);
        (&state.no_send, counts) == (&Some(NoSendReason::NotInChannel), (0, 0))
    };
    state.shows(is_out).await;
    // The operators still take a report of what somebody else wrote.
    let of_others = [MessageAction::Forward, MessageAction::Report];
    let left = pane.shows("$1", |view| view.actions == of_others).await;
    assert_eq!(left.sender, shown.sender);
    let own = pane.shows("own-2", |_| true).await;
    assert_eq!(own.actions, [MessageAction::Forward]);
    let unsent = pane.shows("$3", |_| true).await;
    assert_eq!(unsent.actions, [MessageAction::Forward, MessageAction::Recall]);

    bob.phone.auth.log_out(true).await.unwrap();
    let is_read_only = |state: &ConversationState| state.no_send == Some(NoSendReason::AccountReadOnly);
    state.shows(is_read_only).await;
    let kept = pane.shows("$1", |view| view.actions.is_empty()).await;
    assert_eq!((kept.content, kept.quote), (shown.content, shown.quote));
    let sender = kept.sender.unwrap();
    assert_eq!(sender.role, Some(CommunityRole::Owner));
    let own = pane.shows("own-2", |view| view.actions.is_empty()).await;
    assert_eq!(own.sending, Some(SendState::Sent));
    let unsent = pane.shows("$3", |view| view.actions.is_empty()).await;
    let waits = SendState::Waiting {
        reason: WaitReason::Network,
    };
    assert_eq!(unsent.sending, Some(waits));
    // A page that opens now shows the same.
    let page = bob.opens(&id).await;
    let again = page.open_channel("general".to_owned()).await.unwrap();
    let window = again.open_window(WindowStart::Latest).await.unwrap();
    assert_eq!(window.place().first_unread, None);
    for (id, found) in [("$1", "$1"), ("own-2", "own-2"), ("$2", "own-2")] {
        assert_eq!(his.message(id).await.unwrap().id.as_str(), found);
    }
    assert_eq!(his.message("$4").await.unwrap_err().code, NOT_FOUND);

    bob.phone.auth.log_out(false).await.unwrap();
    state.shows(is_out).await;
    let refused = again.open_window(WindowStart::Latest).await.err().unwrap();
    assert_eq!(refused.code, NO_SESSION);
}

/// The operator of the server suspends the account of the owner.
#[tokio::test]
async fn a_suspended_account_reads_and_takes_back() {
    let world = World::new();
    let (alice, bob) = (App::of(&world, "alice").await, App::of(&world, "bob").await);
    let id = alice.creates("读书会").await;
    bob.joins(&alice, &id, "小波").await;
    let hers = alice.channel(&id, "general").await;
    let mut unsent = message(&hers, 3, &alice.user, text("Oh"));
    unsent.event_id = None;
    let messages = vec![
        message(&hers, 1, &bob.user, text("Hi")),
        message(&hers, 2, &alice.user, answer(1, "Hello")),
        unsent,
    ];
    alice.has(&hers, messages, 0).await;
    let (mut state, mut pane) = (Screen::of(hers.state()), Pane::of(&hers, WindowStart::Latest).await);
    pane.shows("$1", |view| view.actions.len() == 4).await;

    let step = Duration::from_secs(10);
    world.suspend(&alice.user, true);
    let read_only = Some(NoSendReason::AccountReadOnly);
    let is_read_only = |state: &ConversationState| state.no_send == read_only && !state.may_mention_everyone;
    world.meanwhile(step, state.shows(is_read_only)).await;
    pane.shows("$1", |view| view.actions.is_empty()).await;
    for own in ["$2", "$3"] {
        let shown = pane.shows(own, |view| view.actions.len() == 1).await;
        assert_eq!(shown.actions, [MessageAction::Recall]);
    }
    for refused in [
        hers.send(write("Hey")).await.map(drop),
        hers.send_now("$3".to_owned()).await,
        hers.delete("$1".to_owned()).await,
    ] {
        assert_eq!(refused.unwrap_err().code, codes::M_USER_SUSPENDED);
    }

    world.suspend(&alice.user, false);
    world
        .meanwhile(step, state.shows(|state| state.no_send.is_none()))
        .await;
    pane.shows("$1", |view| view.actions.len() == 4).await;
}

/// The community is off the list while the page is open.
#[tokio::test]
async fn messages_outlast_their_community() {
    let world = World::new();
    let alice = App::of(&world, "alice").await;
    let room = RoomId::new("!general:other.test");
    let place = Place {
        community: community(Role::Member, &[]).community,
        key: "general".to_owned(),
        id: ConversationId::of_channel(&room),
        room,
    };
    let core = alice.phone.core.clone();
    let page = Mutex::default();
    let channel = Channel { core, place, page };
    let user = |name: &str| UserId::new(format!("@{name}:other.test"));
    let messages = vec![
        message(&channel, 1, &user("ada"), text("Hi")),
        message(&channel, 2, &user("ben"), answer(1, "Hello")),
    ];
    alice.has(&channel, messages, 2).await;
    let state = Screen::of(channel.state()).shows(|_| true).await;
    assert_eq!((state.no_send, state.unread), (Some(NoSendReason::NotInChannel), 2));
    let mut pane = Pane::of(&channel, WindowStart::Latest).await;
    let (hi, hello) = (pane.shows("$1", |_| true).await, pane.shows("$2", |_| true).await);
    for view in [&hi, &hello] {
        let sender = view.sender.as_ref().unwrap();
        assert_eq!((&sender.name, sender.role, &sender.avatar), (&None, None, &None));
        assert!(!sender.member_id.contains(":other.test"));
        assert_eq!(view.actions, [MessageAction::Forward]);
    }
    assert_ne!(hi.sender.unwrap().member_id, hello.sender.unwrap().member_id);
}

/// It can open a moment before the first sync that brings its messages.
#[tokio::test]
async fn older_messages_wait_for_the_first_ones() {
    let world = World::new();
    let alice = App::of(&world, "alice").await;
    let room = RoomId::new("!general:other.test");
    let place = Place {
        community: community(Role::Member, &[]).community,
        key: "general".to_owned(),
        id: ConversationId::of_channel(&room),
        room,
    };
    let core = alice.phone.core.clone();
    let page = Mutex::default();
    let channel = Channel { core, place, page };
    let messages = channel.now().await.unwrap();
    assert_eq!(messages.start().await.unwrap(), None);
    let mut older = Box::pin(messages.fetch_older());
    assert!(futures::poll!(&mut older).is_pending());
    // Nor does it take what comes in another one for them.
    let elsewhere = alice.creates("读书会").await;
    alice.channel(&elsewhere, "general").await;
    assert!(futures::poll!(&mut older).is_pending());
    alice
        .has(&channel, vec![message(&channel, 1, &alice.user, text("Hi"))], 0)
        .await;
    older.await.unwrap();
}

#[tokio::test]
async fn a_quoted_message_is_asked_for_once() {
    let world = World::new();
    let alice = App::of(&world, "alice").await;
    let id = alice.creates("读书会").await;
    let messages = alice.channel(&id, "general").await.now().await.unwrap();
    let events = ["$1", "$2"].map(EventId::new);
    for event in events.iter().chain(&events) {
        assert_eq!(messages.elsewhere(event), None);
    }
    let mut asked = messages.quoted.lock().unwrap().asked.take().unwrap();
    let mut next = || asked.next().now_or_never().flatten();
    assert_eq!([next(), next()], events.map(Some));
    assert_eq!(next(), None);
}

#[tokio::test]
async fn the_server_is_asked_until_it_answers() {
    let clock = ManualClock::default();
    let (connect, connection) = watch::channel(Connection::NoNetwork);
    let phone = Phone {
        clock: Arc::new(clock.clone()),
        connection,
        runtime: Handle::current(),
    };
    let answers = Mutex::new(vec![Ok(1), Err(ErrorKind::RateLimited), Err(ErrorKind::Network)]);
    let asks = || {
        let answer = answers.lock().unwrap().pop().expect("one answer is enough");
        ready(answer.map_err(|kind| UsirError::new(kind, "USIR_TEST", "refused")))
    };
    let left = || answers.lock().unwrap().len();
    let mut answered = Box::pin(until_answered(&phone, asks));
    let mut is_asking = async || futures::poll!(&mut answered).is_pending();
    assert!(is_asking().await);
    connect.send_replace(Connection::Connecting);
    assert!(is_asking().await);
    assert_eq!(left(), 3, "there is nobody to ask");
    connect.send_replace(Connection::Connected);
    for expected in [2, 1] {
        assert!(is_asking().await);
        clock.advance(ASK_AGAIN - Duration::from_millis(1));
        assert!(is_asking().await);
        assert_eq!(left(), expected);
        clock.advance(Duration::from_millis(1));
    }
    assert_eq!(answered.await, Some(1));

    let refuses = || ready(Err::<u32, _>(not_allowed()));
    assert_eq!(until_answered(&phone, refuses).await, None);
}

/// An own message with the ID from before the server had it, which it keeps.
fn own(channel: &Channel, n: i64, sender: &UserId, content: Value) -> MessageRecord {
    MessageRecord {
        id: MessageId::new(format!("own-{n}")),
        ..message(channel, n, sender, content)
    }
}

fn marked(mut record: MessageRecord, marks: Marks) -> MessageRecord {
    assert!(record.set_marks(&marks));
    record
}

#[tokio::test]
async fn own_messages_say_how_far_they_are() {
    use MessageAction::{Forward, Quote as Answer, Recall, SendNow};
    let world = World::new();
    let alice = App::of(&world, "alice").await;
    let id = alice.creates("读书会").await;
    let hers = alice.channel(&id, "general").await;
    let messages = hers.now().await.unwrap();
    let mut unsent = own(&hers, 2, &alice.user, text("Hello"));
    unsent.event_id = None;
    let error = UsirError::new(ErrorKind::RateLimited, codes::M_LIMIT_EXCEEDED, "too many");
    let waits = |reason| SendState::Waiting { reason };
    let mut taken_back = unsent.clone();
    taken_back.recall(RecalledBy::Sender);
    let by = crate::api::conversation::RecalledBy::Sender;
    let (hello, gone) = (says("Hello"), MessageContent::Recalled { by });
    for (state, shown, is_up_to_her) in [
        (OutgoingState::Sending, SendState::Sending, false),
        (OutgoingState::Waiting, waits(WaitReason::Network), false),
        (OutgoingState::FromBackup, waits(WaitReason::FromBackup), true),
        (OutgoingState::Failed(error.clone()), SendState::Failed { error }, true),
    ] {
        assert_eq!(send_state(Some(state)), shown);
        let actions = |message, content| messages.actions(message, content, Some(&shown));
        let again: &[MessageAction] = if is_up_to_her { &[SendNow] } else { &[] };
        assert_eq!(actions(&unsent, &hello), [again, &[Forward, Recall]].concat());
        // Nobody sends where they may not write, but they still take it back.
        messages.may.lock().unwrap().send = false;
        assert_eq!(actions(&unsent, &hello), [Forward, Recall]);
        messages.look();
        assert_eq!(actions(&taken_back, &gone), []);
    }
    let sent = messages.view(&own(&hers, 1, &alice.user, text("Hi")));
    assert_eq!(
        (sent.sending, sent.message_id.as_str()),
        (Some(SendState::Sent), "own-1")
    );
    assert_eq!(sent.actions, [Answer, Forward, Recall]);

    // The page looks again at those for which something is new.
    let is = |state| {
        let id = unsent.id.clone();
        messages.are_on_their_way(vec![Outgoing { id, state }])
    };
    let anew = [Anew::Message(unsent.id.clone())];
    assert_eq!(is(OutgoingState::Sending), anew);
    assert_eq!(is(OutgoingState::Sending), []);
    assert_eq!(is(OutgoingState::Waiting), anew);
    assert_eq!(messages.are_on_their_way(Vec::new()), anew);
}

#[tokio::test]
async fn a_message_goes_out_as_the_user_wrote_it() {
    let world = World::new();
    let (alice, bob) = (App::of(&world, "alice").await, App::of(&world, "bob").await);
    let id = alice.creates("读书会").await;
    bob.joins(&alice, &id, "小波").await;
    let (hers, his) = (alice.channel(&id, "general").await, bob.channel(&id, "general").await);
    let mut unsent = own(&hers, 3, &alice.user, text("Hello?"));
    unsent.event_id = None;
    let messages = vec![
        message(&hers, 1, &bob.user, text("Hi")),
        own(&hers, 2, &alice.user, text("Hello")),
        unsent,
    ];
    alice.has(&hers, messages.clone(), 0).await;
    bob.has(&his, messages, 0).await;
    let mut pane = Pane::of(&hers, WindowStart::Latest).await;
    let bobs = pane.shows("$1", |_| true).await.sender.unwrap().member_id;
    let new = |text: &str, mentions: Vec<Mention>, reply_to: Option<&str>| {
        let text = text.to_owned();
        NewMessage {
            content: NewContent::Text { text, mentions },
            reply_to: reply_to.map(str::to_owned),
        }
    };
    let at = |start, end, target| Mention { start, end, target };
    let to_bob = at(1, 4, MentionTarget::Member { member_id: bobs });
    let to_all = at(5, 9, MentionTarget::Everyone);
    let to_send = async |messages: &Messages, message: NewMessage| {
        let (content, file) = messages.to_send(message.content.into(), message.reply_to).await?;
        assert!(file.is_none());
        Ok::<Value, UsirError>(content.into())
    };
    let her_now = hers.now().await.unwrap();
    let to_both = new(
        " @小波 @所有人 早 ",
        vec![to_bob.clone(), to_all.clone()],
        Some("own-2"),
    );
    let expected = json!({
        "msgtype": "m.text",
        "body": "@小波 @所有人 早",
        "m.mentions": { "user_ids": [bob.user], "room": true },
        "org.usir.mentions": { "v": 1, "places": [
            { "start": 0, "end": 3, "user_id": bob.user },
            { "start": 4, "end": 8, "room": true },
        ]},
        "m.relates_to": { "m.in_reply_to": { "event_id": "$2" } },
    });
    assert_eq!(to_send(&her_now, to_both).await.unwrap(), expected);
    // A quote may name it by its event.
    let sent = to_send(&her_now, new("早", vec![], Some("$2"))).await.unwrap();
    assert_eq!(sent[RELATES], expected[RELATES]);
    let plain = to_send(&her_now, new("早", vec![], None)).await.unwrap();
    assert_eq!(plain, json!({ "msgtype": "m.text", "body": "早", "m.mentions": {} }));
    // Nor does a file mention anybody, whatever its name.
    let file = NewContent::File {
        path: "copy".to_owned(),
        name: "@小波".to_owned(),
    };
    let (content, file) = her_now.to_send(file.into(), None).await.unwrap();
    assert_eq!(Value::from(content), json!({ "m.mentions": {} }));
    assert!(file.is_some());

    let refused = async |messages: &Messages, message: NewMessage| {
        let refusal = to_send(messages, message).await.unwrap_err();
        refusal.code
    };
    // What the server does not have yet cannot be answered.
    for quoted in ["own-3", "own-4"] {
        assert_eq!(refused(&her_now, new("早", vec![], Some(quoted))).await, NOT_FOUND);
    }
    let nobody = MentionTarget::Member {
        member_id: "nobody".to_owned(),
    };
    assert_eq!(
        refused(&her_now, new("@所有人", vec![at(0, 4, nobody)], None)).await,
        INVALID_INPUT
    );
    assert_eq!(refused(&her_now, new(" ", vec![], None)).await, INVALID_INPUT);
    let his_now = his.now().await.unwrap();
    assert_eq!(to_send(&his_now, new("早", vec![], None)).await.unwrap(), plain);
    let to_all = at(0, 4, MentionTarget::Everyone);
    assert_eq!(
        refused(&his_now, new("@所有人", vec![to_all], None)).await,
        codes::M_FORBIDDEN
    );
    let news = bob.channel(&id, "announcements").await.now().await.unwrap();
    assert_eq!(refused(&news, new("早", vec![], None)).await, codes::M_FORBIDDEN);
}

#[tokio::test]
async fn a_message_is_taken_back_by_whoever_may() {
    let world = World::new();
    let (alice, bob) = (App::of(&world, "alice").await, App::of(&world, "bob").await);
    let id = alice.creates("读书会").await;
    bob.joins(&alice, &id, "小波").await;
    let (hers, his) = (alice.channel(&id, "general").await, bob.channel(&id, "general").await);
    let mut gone = message(&hers, 3, &bob.user, text("Oh"));
    gone.recall(RecalledBy::Sender);
    let messages = vec![
        message(&hers, 1, &bob.user, text("Hi")),
        message(&hers, 2, &alice.user, text("Hello")),
        gone,
    ];
    alice.has(&hers, messages.clone(), 0).await;
    bob.has(&his, messages, 0).await;
    let to = async |channel: &Channel, id: &str, way| {
        let taken = channel.now().await.unwrap().to_take_back(id.to_owned(), way).await;
        let taken = taken.map(|id| id.map(|id| id.to_string()));
        taken.map_err(|refusal| refusal.code)
    };
    let (recall, delete) = (MessageAction::Recall, MessageAction::Delete);
    let (is_one, refused) = (|id: &str| Ok(Some(id.to_owned())), Err(codes::M_FORBIDDEN.to_owned()));
    assert_eq!(to(&hers, "$2", recall).await, is_one("$2"));
    assert_eq!(to(&hers, "$1", recall).await, refused);
    assert_eq!(to(&hers, "$1", delete).await, is_one("$1"));
    assert_eq!(to(&his, "$1", recall).await, is_one("$1"));
    assert_eq!(to(&his, "$2", delete).await, refused);
    for channel in [&hers, &his] {
        assert_eq!(to(channel, "$3", recall).await, Ok(None), "it is gone already");
        assert_eq!(to(channel, "$4", recall).await, Err(NOT_FOUND.to_owned()));
    }
}

/// The server could have written them itself.
#[tokio::test]
async fn nobody_is_named_when_nobody_vouches_for_it() {
    let world = World::new();
    let (alice, bob) = (App::of(&world, "alice").await, App::of(&world, "bob").await);
    let id = alice.creates("读书会").await;
    bob.joins(&alice, &id, "小波").await;
    let hers = alice.channel(&id, "general").await;
    let doubt = |doubt| Marks {
        doubt: Some(doubt),
        sent_at: Some(Timestamp::from_millis(100)),
        ..Marks::default()
    };
    let unreadable = |why| Marks {
        unreadable: Some(why),
        ..Marks::default()
    };
    let mut to_her = answer(1, "@alice Hi");
    to_her["m.mentions"] = json!({ "user_ids": [alice.user], "room": true });
    let mut taken_back = marked(message(&hers, 6, &bob.user, text("Hm")), doubt(Doubt::UnknownDevice));
    let mut never_read = marked(
        message(&hers, 11, &bob.user, json!({})),
        unreadable(Unreadable::KeyMissing),
    );
    for one in [&mut taken_back, &mut never_read] {
        one.recall(RecalledBy::Sender);
    }
    let messages = vec![
        marked(message(&hers, 1, &bob.user, text("Hi")), doubt(Doubt::HandedOver)),
        marked(message(&hers, 2, &bob.user, to_her), doubt(Doubt::NotEncrypted)),
        marked(
            message(&hers, 3, &alice.user, json!({ "msgtype": "m.image", "body": "a.jpg" })),
            doubt(Doubt::UnknownDevice),
        ),
        marked(
            message(&hers, 4, &bob.user, json!({})),
            unreadable(Unreadable::KeyMissing),
        ),
        marked(message(&hers, 5, &bob.user, json!({})), unreadable(Unreadable::Damaged)),
        taken_back,
        message(&hers, 7, &alice.user, answer(1, "a")),
        message(&hers, 8, &alice.user, answer(2, "b")),
        message(&hers, 9, &alice.user, answer(4, "c")),
        message(&hers, 10, &alice.user, answer(6, "d")),
        never_read,
        message(&hers, 12, &alice.user, answer(11, "e")),
    ];
    alice.has(&hers, messages, 5).await;
    let mut pane = Pane::of(&hers, WindowStart::Latest).await;

    let handed_over = pane.shows("$1", |_| true).await;
    assert_eq!(handed_over.unproven, Some(UnprovenReason::HandedOver));
    assert_eq!((handed_over.content, handed_over.sent_at_ms), (says("Hi"), 100));
    assert!(handed_over.sender.is_some());
    let unvouched = |reason, text: Option<&str>| MessageContent::Unvouched {
        reason,
        text: text.map(str::to_owned),
    };
    let not_encrypted = pane.shows("$2", |_| true).await;
    let expected = MessageView {
        message_id: "$2".to_owned(),
        sender: None,
        outgoing: false,
        sent_at_ms: 100,
        content: unvouched(UnvouchedReason::NotEncrypted, Some("@alice Hi")),
        quote: None,
        mentions_me: false,
        unproven: None,
        deleted_by_operator: false,
        sending: None,
        path: None,
        actions: vec![MessageAction::Delete],
    };
    assert_eq!(not_encrypted, expected);
    // Also when it claims to be from this account.
    let expected = MessageView {
        message_id: "$3".to_owned(),
        content: unvouched(UnvouchedReason::UnknownDevice, None),
        ..expected
    };
    assert_eq!(pane.shows("$3", |_| true).await, expected);
    for (id, reason) in [("$4", UnreadableReason::NotThereYet), ("$5", UnreadableReason::Damaged)] {
        let view = pane.shows(id, |_| true).await;
        assert_eq!(view.content, MessageContent::Unreadable { reason });
        assert_eq!(
            (view.sender.is_some(), view.actions),
            (true, vec![MessageAction::Delete])
        );
    }
    let gone = pane.shows("$6", |_| true).await;
    let by = crate::api::conversation::RecalledBy::Sender;
    assert_eq!((gone.sender, gone.content), (None, MessageContent::Recalled { by }));
    let gone = pane.shows("$11", |_| true).await;
    assert_eq!(
        (gone.sender.is_some(), gone.content),
        (true, MessageContent::Recalled { by })
    );
    // Nor does an answer say what one of them says.
    let quoted = [
        ("$7", Some((PreviewKind::Text, Some("Hi")))),
        ("$8", None),
        ("$9", None),
        ("$10", None),
        ("$12", Some((PreviewKind::Recalled, None))),
    ];
    for (answer, says) in quoted {
        let quote = pane.shows(answer, |_| true).await.quote.unwrap();
        let quoted = quote
            .quoted
            .as_ref()
            .map(|quoted| (quoted.kind, quoted.text.as_deref()));
        assert_eq!(quoted, says, "{answer}");
    }
    let state = Screen::of(hers.state()).shows(|_| true).await;
    assert_eq!((state.unread, state.unread_mentions), (5, 0));
}

/// One that this account sent has the ID from before it had an event.
#[tokio::test]
async fn an_answer_finds_an_own_message_by_its_event() {
    let world = World::new();
    let (alice, bob) = (App::of(&world, "alice").await, App::of(&world, "bob").await);
    let id = alice.creates("读书会").await;
    bob.joins(&alice, &id, "小波").await;
    let hers = alice.channel(&id, "general").await;
    let messages = vec![
        own(&hers, 1, &alice.user, text("Hi")),
        message(&hers, 2, &bob.user, answer(1, "Hello")),
    ];
    alice.has(&hers, messages, 0).await;
    let mut pane = Pane::of(&hers, WindowStart::Latest).await;
    let quote = pane.shows("$2", |_| true).await.quote.unwrap();
    assert_eq!(
        (quote.message_id.as_str(), quote.quoted.unwrap().text.as_deref()),
        ("own-1", Some("Hi"))
    );
    // Which is looked at again with that.
    let answer = message(&hers, 2, &bob.user, answer(1, "Hello"));
    let shown = hers.now().await.unwrap().show(&answer).await.unwrap().unwrap();
    assert_eq!(shown.quotes.unwrap().as_str(), "own-1");
    let mut hi = own(&hers, 1, &alice.user, text("Hi"));
    hi.recall(RecalledBy::Sender);
    alice.has(&hers, vec![hi], 0).await;
    let is_gone = |quote: &Quote| quote.quoted.as_ref().unwrap().kind == PreviewKind::Recalled;
    pane.shows("$2", |view| view.quote.as_ref().is_some_and(is_gone)).await;
}

#[tokio::test]
async fn a_draft_stays_with_the_channel() {
    let world = World::new();
    let (alice, bob) = (App::of(&world, "alice").await, App::of(&world, "bob").await);
    let id = alice.creates("读书会").await;
    bob.joins(&alice, &id, "小波").await;
    let (his, news) = (
        bob.channel(&id, "general").await,
        bob.channel(&id, "announcements").await,
    );
    assert_eq!(his.draft().await.unwrap(), None);
    bob.has(&his, vec![message(&his, 1, &alice.user, text("Hi"))], 0).await;
    let mut pane = Pane::of(&his, WindowStart::Latest).await;
    let alice_to_him = pane.shows("$1", |_| true).await.sender.unwrap().member_id;
    let mention = |member_id: &str| Mention {
        start: 0,
        end: 6,
        target: MentionTarget::Member {
            member_id: member_id.to_owned(),
        },
    };
    let draft = |member_id: &str| Draft {
        text: "@alice ".to_owned(),
        mentions: vec![mention(member_id)],
        reply_to: Some("$1".to_owned()),
    };
    his.save_draft(Some(draft(&alice_to_him))).await.unwrap();
    assert_eq!(his.draft().await.unwrap(), Some(draft(&alice_to_him)));
    assert_eq!(news.draft().await.unwrap(), None);

    // It is there to be read, whatever handles the app has by then.
    bob.phone.auth.log_out(true).await.unwrap();
    let kept = pane.shows("$1", |view| view.actions.is_empty()).await;
    let now = kept.sender.unwrap().member_id;
    assert_ne!(now, alice_to_him);
    assert_eq!(his.draft().await.unwrap(), Some(draft(&now)));
    assert_eq!(his.save_draft(None).await.unwrap_err().code, NO_SESSION);
}

#[tokio::test]
async fn a_channel_opens_once_it_has_a_room() {
    let world = World::new();
    let alice = App::of(&world, "alice").await;
    let id = alice.creates("读书会").await;
    alice.channel(&id, "general").await;
    let page = alice.opens(&id).await;
    assert!(page.open_channel("general".to_owned()).await.is_ok());
    let refused = page.open_channel("nothing".to_owned()).await;
    assert_eq!(refused.err().unwrap().code, NOT_FOUND);
}

/// A community of which the user is a member with three channels.
fn community(role: Role, actions: &[Action]) -> CommunityView {
    let channel = |key: &str, kind| ChannelView {
        key: key.to_owned(),
        name: key.to_owned(),
        kind,
        order: 0,
        room: None,
        access: ChannelAccess::Joined {
            history: HistoryAccess::Full,
        },
    };
    CommunityView {
        community: CommunityRef {
            server_name: "usir.test".to_owned(),
            space_id: RoomId::new("!space"),
        },
        name: "读书会".to_owned(),
        avatar: None,
        description: None,
        state: CommunityState::Member,
        invited_by: None,
        since: None,
        reason: None,
        role,
        nickname: None,
        own_avatar: None,
        join_mode: Some(JoinMode::Open),
        settings: Some(SettingsView {
            retention_days: 30,
            history_visible: true,
            file_uploaders: FileUploaders::Members,
            join_question: None,
            listing: None,
        }),
        channels: vec![
            channel("announcements", ChannelKind::Announcement),
            channel("files", ChannelKind::Files),
            channel("general", ChannelKind::Chat),
        ],
        actions: actions.to_vec(),
        applications: 0,
        dissolves: None,
        hints: Vec::new(),
    }
}

/// Why the user cannot send in the news, the files and a chat channel.
fn reasons(community: &CommunityView) -> [Option<NoSendReason>; 3] {
    ["announcements", "files", "general"].map(|key| no_send(community, key))
}

#[test]
fn a_channel_says_why_the_user_cannot_send() {
    use NoSendReason::{AdminsOnly, CommunityClosing, Muted, MutedAll, NotInChannel};
    let all = [Action::PostAnnouncement, Action::UploadFile, Action::PostInChat];
    let admin = community(Role::Admin, &all);
    assert_eq!(reasons(&admin), [None, None, None]);
    assert!(manages(&admin) && !manages(&community(Role::Member, &all)));
    assert_eq!(no_send(&admin, "gone"), Some(NotInChannel));

    let mut member = community(Role::Member, &all[1..]);
    assert_eq!(reasons(&member), [Some(AdminsOnly), None, None]);
    let mut settings = member.settings.clone().unwrap();
    settings.file_uploaders = FileUploaders::Admins;
    member.settings = Some(settings);
    member.actions = vec![Action::PostInChat];
    assert_eq!(reasons(&member), [Some(AdminsOnly), Some(AdminsOnly), None]);

    let mut muted = community(Role::Member, &[]);
    muted.hints = vec![Hint::MutedAll];
    assert_eq!(reasons(&muted), [Some(AdminsOnly), Some(MutedAll), Some(MutedAll)]);
    let until = Timestamp::from_millis(5);
    muted.hints.push(Hint::Muted { until });
    let own = Some(Muted { until_ms: 5 });
    assert_eq!(reasons(&muted), [Some(AdminsOnly), own, own]);

    let mut closing = admin.clone();
    closing.dissolves = Some(Timestamp::from_millis(9));
    closing.channels[2].access = ChannelAccess::Invited;
    let until = Some(CommunityClosing { dissolves_at_ms: 9 });
    assert_eq!(reasons(&closing), [until, until, Some(NotInChannel)]);
    assert!(!manages(&closing));

    let mut out = admin.clone();
    out.channels[2].access = ChannelAccess::Invited;
    assert_eq!(reasons(&out), [None, None, Some(NotInChannel)]);
    out.state = CommunityState::Dissolved { at: None };
    assert_eq!(reasons(&out), [Some(NotInChannel); 3]);
    assert!(!manages(&out));
}

#[test]
fn only_those_who_can_send_mention_everyone() {
    let read_only = Some(NoSendReason::AccountReadOnly);
    for (role, no_send, may) in [
        (Role::Owner, None, true),
        (Role::Admin, None, true),
        (Role::Admin, read_only, false),
        (Role::Member, None, false),
    ] {
        let quiet = QuietRooms::default();
        let now = state(Some(&community(role, &[])), no_send, (0, 0), &quiet);
        assert_eq!((now.may_mention_everyone, now.no_send), (may, no_send));
    }
}

#[test]
fn a_channel_says_why_there_is_nothing_older() {
    let reason = crate::api::community::SinceJoinedReason::HistoryOff;
    for (start, shown) in [
        (Start::Beginning, HistoryStart::Beginning),
        (Start::Deleted, HistoryStart::Deleted),
        (
            Start::Joined(SinceJoinedReason::HistoryOff),
            HistoryStart::Joined { reason },
        ),
    ] {
        assert_eq!(HistoryStart::from(start), shown);
    }
}
