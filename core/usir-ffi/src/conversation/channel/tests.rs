// SPDX-License-Identifier: AGPL-3.0-only

//! The channels from what the app calls to what it shows, with messages that
//! a test puts into the archive.

use serde_json::json;
use tokio::sync::watch;
use usir_community::Role;
use usir_community::view::{SettingsView, SinceJoinedReason};
use usir_core::SystemClock;
use usir_types::archive::{ConversationKind, ConversationRecord, Mutation, RecalledBy};
use usir_types::clock::timeout;
use usir_types::error::codes::{NO_SESSION, NOT_FOUND};
use usir_types::{EventId, JoinMode, Timestamp};

use super::*;
use crate::api::chats::PreviewKind;
use crate::api::communities::{CommunitiesApi, NewCommunity};
use crate::api::community::{ChannelAccess as Access, Community, CommunityView as Page};
use crate::api::conversation::{QuotedMessage, TimelineDiff};
use crate::session::tests::{Phone, World};

/// What the app shows of a stream: the latest that came.
struct Screen<T>(watch::Receiver<Option<T>>);

impl<T: Clone + Send + Sync + 'static> Screen<T> {
    fn of(mut stream: BoxStream<'static, T>) -> Self {
        let (shown, screen) = watch::channel(None);
        tokio::spawn(async move {
            while let Some(now) = stream.next().await {
                shown.send_replace(Some(now));
            }
        });
        Self(screen)
    }

    /// Waits until it shows what is `so`.
    async fn shows(&mut self, so: impl Fn(&T) -> bool) -> T {
        let is_so = self.0.wait_for(|shown| shown.as_ref().is_some_and(&so));
        let shown = timeout(&SystemClock, Duration::from_secs(10), is_so).await;
        let shown = shown.expect("it does not show").expect("the stream has ended");
        shown.clone().expect("something shows")
    }
}

/// A window that the app has open.
struct Pane {
    window: Window,
    items: Screen<Vec<TimelineItem>>,
}

impl Pane {
    async fn of(channel: &Channel, start: WindowStart) -> Self {
        let window = channel.open_window(start).await.unwrap();
        let (shown, screen) = watch::channel(None);
        window.items(move |batch| {
            shown.send_modify(|items: &mut Option<Vec<TimelineItem>>| {
                let items = items.get_or_insert_default();
                for change in batch {
                    match change {
                        TimelineDiff::Reset { items: all } => *items = all,
                        TimelineDiff::Insert { index, item } => items.insert(index as usize, item),
                        TimelineDiff::Update { index, item } => items[index as usize] = item,
                        TimelineDiff::Remove { index } => drop(items.remove(index as usize)),
                    }
                }
            });
            true
        });
        Self {
            window,
            items: Screen(screen),
        }
    }

    /// The message `id` once it is `so`.
    async fn shows(&mut self, id: &str, so: impl Fn(&MessageView) -> bool) -> MessageView {
        let find = |items: &[TimelineItem]| {
            items.iter().find_map(|item| match item {
                TimelineItem::Message { message } if message.message_id == id => Some(message.clone()),
                _ => None,
            })
        };
        let items = self.items.shows(|items| find(items).is_some_and(|it| so(&it))).await;
        find(&items).unwrap()
    }
}

/// An app with somebody logged in.
struct App {
    phone: Phone,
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
        let new = NewCommunity {
            name: name.to_owned(),
            description: None,
            join_mode: crate::api::community::JoinMode::Approval,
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

    /// Has these in the archive.
    async fn has(&self, channel: &Channel, messages: Vec<MessageRecord>, unread: u32) {
        let id = &channel.place.id;
        let conversation = ConversationRecord {
            id: id.clone(),
            kind: ConversationKind::Channel,
            room_id: None,
            last_activity: Timestamp::from_millis(0),
            data: json!({}),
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

#[tokio::test]
async fn messages_show_with_who_wrote_them_and_what_the_user_may_do() {
    use MessageAction::{Delete, Forward, Quote as Answer, Recall, Report};
    let world = World::new();
    let (alice, bob) = (App::of(&world, "alice").await, App::of(&world, "bob").await);
    let id = alice.creates("读书会").await;
    bob.joins(&alice, &id, "小波").await;
    let (hers, his) = (alice.channel(&id, "general").await, bob.channel(&id, "general").await);
    let mut taken_back = message(&hers, 3, &bob.user, text("Oh"));
    taken_back.recall(RecalledBy::Admin);
    let mut unsent = message(&hers, 5, &alice.user, answer(9, "Where?"));
    unsent.event_id = None;
    let messages = vec![
        message(&hers, 1, &bob.user, text("Hi")),
        message(&hers, 2, &alice.user, answer(1, "Hello")),
        taken_back,
        message(&hers, 4, &bob.user, answer(3, "Sorry")),
        unsent,
        message(&hers, 6, &bob.user, json!({ GAP: {} })),
        message(&hers, 7, &bob.user, json!({ NOTE: {} })),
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
        sending: None,
        path: None,
        actions: vec![Answer, Forward, Delete, Report],
    };
    assert_eq!(hi, expected);

    let items = pane.items.shows(|items| items.len() == 6).await;
    let views: Vec<&MessageView> = items
        .iter()
        .filter_map(|item| match item {
            TimelineItem::Message { message } => Some(message),
            _ => None,
        })
        .collect();
    let [_, hello, gone, sorry, unsent] = views[..] else {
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
    // The phone does not have what it answers.
    let quote = Quote {
        message_id: "$9".to_owned(),
        quoted: None,
    };
    assert_eq!(unsent.quote, Some(quote));
    let waits = SendState::Waiting {
        reason: WaitReason::Network,
    };
    assert_eq!(
        (&unsent.sending, &unsent.actions[..]),
        (&Some(waits), &[Forward, Recall][..])
    );
    let gap = TimelineItem::Gap {
        id: "$6".to_owned(),
        state: GapState::Open,
    };
    assert_eq!(items[5], gap);

    // To an ordinary member it is another one.
    let mut pane = Pane::of(&his, WindowStart::Latest).await;
    let own = pane.shows("$1", |_| true).await;
    assert_eq!((own.outgoing, own.actions), (true, vec![Answer, Forward, Recall]));
    let hello = pane.shows("$2", |_| true).await;
    assert_eq!((hello.outgoing, hello.actions), (false, vec![Answer, Forward, Report]));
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

    let to_bob = |body: &str, entries: Value| {
        let mut content = text(body);
        content["m.mentions"] = json!({ "user_ids": [bob.user], "room": true });
        content["org.usir.mentions"] = entries;
        content
    };
    let him = json!({ "start": 0, "end": 3, "user_id": bob.user });
    let her = json!({ "start": 0, "end": 6, "user_id": alice.user });
    let everyone = json!({ "start": 4, "end": 7, "room": true });
    let mut to_her = text("@alice 早");
    to_her["m.mentions"] = json!({ "user_ids": [alice.user], "room": true });
    to_her["org.usir.mentions"] = json!([her]);
    let messages = vec![
        message(&his, 1, &alice.user, to_bob("@小波 @全体", json!([him, everyone]))),
        message(&his, 2, &bob.user, to_her),
        message(&his, 3, &alice.user, text("在吗")),
        message(&his, 4, &alice.user, to_bob("@小波", json!([]))),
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
    assert_eq!(pane.window.place().message_id.as_deref(), Some("$4"));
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
    let from_him = message(&his, 5, &bob.user, to_bob("@全体", json!([])));
    let hers = alice.channel(&id, "general").await;
    alice.has(&hers, vec![from_him], 1).await;
    let mut state = Screen::of(hers.state());
    let now = state.shows(|state| state.unread == 1).await;
    assert_eq!((now.unread_mentions, now.may_mention_everyone), (0, true));

    // What is taken back mentions nobody.
    let mut taken_back = message(&his, 4, &alice.user, text(""));
    taken_back.recall(RecalledBy::Sender);
    bob.has(&his, vec![taken_back], 2).await;
    Screen::of(his.state())
        .shows(|state| state.unread == 2 && state.unread_mentions == 0)
        .await;
}

#[tokio::test]
async fn a_channel_stays_to_be_read() {
    let world = World::new();
    let (alice, bob) = (App::of(&world, "alice").await, App::of(&world, "bob").await);
    let id = alice.creates("读书会").await;
    bob.joins(&alice, &id, "小波").await;
    let his = bob.channel(&id, "general").await;
    let hi = message(&his, 1, &alice.user, answer(1, "Hi"));
    bob.has(&his, vec![hi], 1).await;
    let (mut state, mut pane) = (Screen::of(his.state()), Pane::of(&his, WindowStart::FirstUnread).await);
    let shown = pane.shows("$1", |view| view.actions.len() == 3).await;

    bob.api.leave_community(id.clone()).await.unwrap();
    let is_out = |state: &ConversationState| state.no_send == Some(NoSendReason::NotInChannel);
    assert_eq!(state.shows(is_out).await.unread, 1);
    let left = pane.shows("$1", |view| view.actions == [MessageAction::Forward]).await;
    assert_eq!(left.sender, shown.sender);

    bob.phone.auth.log_out(true).await.unwrap();
    let is_read_only = |state: &ConversationState| state.no_send == Some(NoSendReason::AccountReadOnly);
    state.shows(is_read_only).await;
    let kept = pane.shows("$1", |view| view.actions.is_empty()).await;
    assert_eq!((kept.content, kept.quote), (shown.content, shown.quote));
    let sender = kept.sender.unwrap();
    assert_eq!(sender.role, Some(CommunityRole::Owner));
    // A page that opens now shows the same.
    let page = bob.opens(&id).await;
    let again = page.open_channel("general".to_owned()).await.unwrap();
    let window = again.open_window(WindowStart::Latest).await.unwrap();
    assert_eq!(window.place().first_unread.as_deref(), Some("$1"));
    assert!(his.message("$1").await.is_ok());
    assert_eq!(his.message("$2").await.unwrap_err().code, NOT_FOUND);

    bob.phone.auth.log_out(false).await.unwrap();
    state.shows(is_out).await;
    let refused = again.open_window(WindowStart::Latest).await.err().unwrap();
    assert_eq!(refused.code, NO_SESSION);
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
        unread: 0,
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
        unread: 0,
        actions: actions.to_vec(),
        applications: 0,
        hints: Vec::new(),
    }
}

/// Why the user cannot send in the news, the files and a chat channel.
fn reasons(community: &CommunityView) -> [Option<NoSendReason>; 3] {
    ["announcements", "files", "general"].map(|key| no_send(community, key))
}

#[test]
fn a_channel_says_why_the_user_cannot_send() {
    use NoSendReason::{AdminsOnly, Muted, MutedAll, NotInChannel};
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

    let mut out = admin.clone();
    out.channels[2].access = ChannelAccess::Invited;
    assert_eq!(reasons(&out), [None, None, Some(NotInChannel)]);
    out.state = CommunityState::Dissolved { at: None };
    assert_eq!(reasons(&out), [Some(NotInChannel); 3]);
    assert!(!manages(&out));
}

#[test]
fn the_messages_begin_where_the_user_joined_or_at_the_first_one() {
    let mut view = community(Role::Member, &[]);
    assert_eq!(start(Some(&view), "general"), HistoryStart::Beginning);
    assert_eq!(start(None, "general"), HistoryStart::Beginning);
    view.channels[2].access = ChannelAccess::Joined {
        history: HistoryAccess::SinceJoined {
            joined_at: None,
            reason: SinceJoinedReason::HistoryOff,
        },
    };
    let reason = crate::api::community::SinceJoinedReason::HistoryOff;
    assert_eq!(start(Some(&view), "general"), HistoryStart::Joined { reason });
    assert_eq!(start(Some(&view), "files"), HistoryStart::Beginning);
}
