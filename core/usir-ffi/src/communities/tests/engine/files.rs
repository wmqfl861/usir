// SPDX-License-Identifier: AGPL-3.0-only

//! The group files, from what somebody sends to what the page of the files
//! shows on every phone.

use std::fs;

use tempfile::TempDir;
use tokio::sync::watch;
use usir_testkit::matrix::FileRequest;
use usir_types::MessageId;
use usir_types::archive::RecalledBy;
use usir_types::error::codes::{M_LIMIT_EXCEEDED, NETWORK};
use usir_types::error_codes::USIR_MEDIA_QUOTA_EXCEEDED;
use usir_types::media::MediaUri;

use super::*;
use crate::api::community::{FileSpace, GroupFilesState, OlderFiles};
use crate::api::conversation::{
    AttachmentInfo, AttachmentState, Conversation, MessageAction, NewContent, NewMessage, SendState, UnreadableReason,
};

/// The page of the group files.
struct Page {
    files: GroupFiles,
    list: List<GroupFileListDiff>,
    state: watch::Receiver<GroupFilesState>,
}

impl Page {
    async fn of(app: &App, id: &str) -> Self {
        let files = GroupFiles::open(&app.phone.core, &named(id).unwrap());
        Self {
            list: List::of(files.list()).await,
            state: files.state(),
            files,
        }
    }

    /// Waits until the list has these and nothing else.
    async fn lists(&mut self, expected: &[&str]) {
        self.list.until(|files| names(files) == expected).await;
    }

    async fn is(&mut self, so: impl Fn(&GroupFilesState) -> bool) -> GroupFilesState {
        let is_so = timeout(&SystemClock, Duration::from_secs(20), self.state.wait_for(so));
        is_so.await.expect("it does not show").unwrap().clone()
    }

    /// Waits until the phone knows of all files.
    async fn is_complete(&mut self) {
        self.is(|state| state.older == OlderFiles::Complete).await;
    }

    /// Waits until the page shows that the files of the community take this
    /// much space.
    async fn has_used(&mut self, two: &Two, bytes: u64) {
        let is_counted = |state: &GroupFilesState| matches!(&state.space, Some(space) if space.used_bytes == bytes);
        let counted = self.is(is_counted);
        two.world.meanwhile(Duration::from_millis(100), counted).await;
    }

    /// Waits until it did not get the older ones for want of a network.
    async fn fails(&mut self) {
        let has_failed = |state: &GroupFilesState| match &state.older {
            OlderFiles::Failed { error } => error.code == NETWORK,
            _ => false,
        };
        self.is(has_failed).await;
    }
}

impl Two {
    /// How much space the files of whom take, as the owner sees it.
    async fn usage(&self) -> Vec<(String, u64)> {
        let community = self.alice.opens(&self.id).await;
        let usage = community.file_usage().await.unwrap().into_iter();
        usage.map(|usage| (usage.user_id, usage.used_bytes)).collect()
    }
}

/// What the app calls them.
fn names(files: &[MessageView]) -> Vec<&str> {
    let names = files.iter().map(|message| match &message.content {
        MessageContent::File { file } => file.name.as_deref().unwrap(),
        MessageContent::Image { .. } => "image",
        MessageContent::Voice { .. } => "voice",
        MessageContent::Unreadable { .. } => "unreadable",
        MessageContent::Unvouched { .. } => "unvouched",
        MessageContent::Recalled { .. } => "deleted",
        other => panic!("{other:?}"),
    });
    names.collect()
}

fn file(name: &str) -> Value {
    json!({
        "msgtype": "m.file",
        "body": name,
        "url": "mxc://fake.usir.test/abc",
        "info": { "size": 1234, "mimetype": "application/pdf" },
    })
}

fn text() -> Value {
    json!({ "msgtype": "m.text", "body": "看一下" })
}

/// The files channel as the app of somebody has it open, and a folder with
/// what the user chooses from and saves to.
struct Channel {
    conversation: Conversation,
    dir: TempDir,
}

impl Channel {
    async fn of(app: &App, id: &str) -> Self {
        let community = app.opens(id).await;
        Self {
            conversation: community.open_channel("files".to_owned()).await.unwrap(),
            dir: tempfile::tempdir().unwrap(),
        }
    }

    fn path(&self, name: &str) -> String {
        self.dir.path().join(name).into_os_string().into_string().unwrap()
    }

    /// Sends a file. Gives the ID of the message.
    async fn uploads(&self, name: &str, bytes: &[u8]) -> String {
        fs::write(self.path("chosen"), bytes).unwrap();
        let content = NewContent::File {
            path: self.path("chosen"),
            name: name.to_owned(),
        };
        let reply_to = None;
        self.conversation.send(NewMessage { content, reply_to }).await.unwrap()
    }

    /// What the file of a message has that the user saves.
    async fn saves(&self, message_id: &str) -> Result<Vec<u8>, UsirError> {
        let path = self.path("saved");
        let saved = self.conversation.export_attachment(message_id.to_owned(), path.clone());
        saved.await.map(|()| fs::read(path).unwrap())
    }
}

fn is_here(message: &MessageView) -> bool {
    matches!(&message.content, MessageContent::File { file } if file.state == AttachmentState::Local)
}

/// Why a message did not go out.
fn failure(message: &MessageView) -> Option<&UsirError> {
    match &message.sending {
        Some(SendState::Failed { error }) => Some(error),
        _ => None,
    }
}

#[tokio::test]
async fn the_list_has_what_brings_a_file() {
    let two = Two::meet_in("files").await;
    let mut page = Page::of(&two.bob, &two.id).await;
    assert_eq!(page.list.now(), []);
    let mut image = file("photo.jpg");
    image["msgtype"] = json!("m.image");
    image["info"]["mimetype"] = json!("image/jpeg");
    let mut voice = file("voice.ogg");
    voice["msgtype"] = json!("m.audio");
    voice["org.matrix.msc3245.voice"] = json!({});
    let contract = two.alice.sends(&two.room, file("章程.pdf")).await;
    for content in [text(), image, voice] {
        two.alice.sends(&two.room, content).await;
    }
    page.lists(&["voice", "image", "章程.pdf"]).await;
    page.is_complete().await;

    let shown = &page.list.now()[2];
    let expected = AttachmentInfo {
        name: Some("章程.pdf".to_owned()),
        size: Some(1234),
        media_type: Some("application/pdf".to_owned()),
        state: AttachmentState::Remote,
    };
    assert_eq!(shown.content, MessageContent::File { file: expected });
    assert_eq!((&shown.message_id, shown.outgoing), (&contract.to_string(), false));
    assert_eq!(shown.sender.as_ref().unwrap().role, Some(CommunityRole::Owner));

    // Whoever comes later sees the same, and it stays up to date for both.
    let mut late = List::of(page.files.list()).await;
    assert_eq!(late.now(), page.list.now());
    let nickname = Some("爱丽丝".to_owned());
    let hers = two.alice.opens(&two.id).await;
    hers.set_nickname(nickname.clone()).await.unwrap();
    let are_hers = |files: &[MessageView]| files.iter().all(|file| file.sender.as_ref().unwrap().name == nickname);
    late.until(are_hers).await;
    let mut recalled = two.bob.gets(&two.room, &contract).await;
    recalled.recall(RecalledBy::Sender);
    two.bob.keeps(&recalled).await;
    page.lists(&["voice", "image"]).await;

    let all = Mutation::DeleteConversation(ConversationId::of_channel(&two.room));
    let archive = two.bob.modules().await.archive;
    archive.commit(vec![all]).await.unwrap();
    page.lists(&[]).await;
}

/// From the file that the app has chosen to the one that the app of somebody
/// else has saved.
#[tokio::test]
async fn what_somebody_uploads_gets_to_the_others() {
    let two = Two::meet_in("files").await;
    two.world.server.set_file_limits(5000, 2000);
    let (mut hers, mut his) = (Page::of(&two.alice, &two.id).await, Page::of(&two.bob, &two.id).await);
    let (alice, bob) = (
        Channel::of(&two.alice, &two.id).await,
        Channel::of(&two.bob, &two.id).await,
    );
    let bytes = vec![7; 1234];
    alice.uploads("章程.pdf", &bytes).await;
    his.lists(&["章程.pdf"]).await;
    hers.lists(&["章程.pdf"]).await;
    let id = his.list.now()[0].message_id.clone();
    bob.conversation.download(id.clone()).await.unwrap();
    his.list.until(|files| is_here(&files[0])).await;
    assert!(bob.saves(&id).await.unwrap() == bytes);

    // Members upload as well, for as long as there is room.
    let refused = bob.uploads("合同.pdf", &bytes).await;
    let file = his.list.until(|files| failure(&files[0]).is_some()).await[0].clone();
    let error = failure(&file).unwrap();
    assert_eq!((&file.message_id, &*error.code), (&refused, USIR_MEDIA_QUOTA_EXCEEDED));
    let says = error.params.as_ref().unwrap();
    assert_eq!(
        (says.scope.as_deref(), says.limit_bytes),
        (Some("community"), Some(2000))
    );
    bob.uploads("合影.zip", &bytes[..700]).await;
    hers.lists(&["合影.zip", "章程.pdf"]).await;
    hers.has_used(&two, 1934).await;
    assert_eq!(
        two.usage().await,
        [(two.alice.user.clone(), 1234), (two.bob.user.clone(), 700)]
    );
}

/// The owner deletes what somebody else has uploaded: it is gone from every
/// phone and from the server, and there is room for others again.
#[tokio::test]
async fn what_the_owner_deletes_makes_room() {
    let two = Two::meet_in("files").await;
    two.world.server.set_file_limits(5000, 2000);
    let (mut hers, mut his) = (Page::of(&two.alice, &two.id).await, Page::of(&two.bob, &two.id).await);
    let (alice, bob) = (
        Channel::of(&two.alice, &two.id).await,
        Channel::of(&two.bob, &two.id).await,
    );
    bob.uploads("合影.zip", &[7; 1234]).await;
    hers.lists(&["合影.zip"]).await;
    let photos = hers.list.now()[0].clone();
    alice.conversation.download(photos.message_id.clone()).await.unwrap();
    hers.list.until(|files| is_here(&files[0])).await;
    let refused = alice.uploads("章程.pdf", &[8; 1000]).await;
    let has_failed = |files: &[MessageView]| failure(&files[0]).is_some_and(|e| e.code == USIR_MEDIA_QUOTA_EXCEEDED);
    hers.list.until(has_failed).await;

    let uploaded = two
        .world
        .matrix
        .file_requests()
        .into_iter()
        .find_map(|request| match request {
            FileRequest::Upload(uri) => Some(uri),
            _ => None,
        });
    let uri = uploaded.unwrap();
    assert!(two.world.matrix.file_at(&uri).is_some());
    assert!(photos.actions.contains(&MessageAction::Delete));
    alice.conversation.delete(photos.message_id.clone()).await.unwrap();
    hers.lists(&["章程.pdf"]).await;
    his.lists(&[]).await;
    assert_eq!(two.world.matrix.file_at(&uri), None);
    for channel in [&alice, &bob] {
        let gone = channel.saves(&photos.message_id).await.unwrap_err();
        assert_eq!(gone.kind, ErrorKind::NotFound);
    }
    hers.has_used(&two, 0).await;
    assert_eq!(two.usage().await, []);

    alice.conversation.send_now(refused).await.unwrap();
    his.lists(&["章程.pdf"]).await;
    hers.has_used(&two, 1000).await;
    assert_eq!(two.usage().await, [(two.alice.user.clone(), 1000)]);
    // Nobody but the owner and the admins can delete those of others.
    let contract = his.list.now()[0].clone();
    assert!(!contract.actions.contains(&MessageAction::Delete));
    let refused = bob.conversation.delete(contract.message_id).await.unwrap_err();
    assert_eq!(refused.kind, ErrorKind::Forbidden);
}

#[tokio::test]
async fn the_list_says_where_the_files_are() {
    use AttachmentState::{Local, Remote, Transferring};
    fn are(expected: &[AttachmentState]) -> impl Fn(&[MessageView]) -> bool {
        move |files| {
            let states = files.iter().map(|message| match &message.content {
                MessageContent::File { file } => &file.state,
                other => panic!("{other:?}"),
            });
            states.eq(expected)
        }
    }
    let two = Two::meet_in("files").await;
    let mut page = Page::of(&two.bob, &two.id).await;
    let mut events = Vec::new();
    for name in ["章程.pdf", "合同.pdf"] {
        events.push(two.alice.sends(&two.room, file(name)).await);
    }
    page.list.until(are(&[Remote, Remote])).await;

    let (server, uri) = (&two.world.matrix, MediaUri::parse("mxc://fake.usir.test/abc").unwrap());
    server.put_file(&uri, &[7; 1234]);
    server.stop_files_after(Some(0));
    let (channel, contract) = (ConversationId::of_channel(&two.room), MessageId::of_event(&events[0]));
    let media = two.bob.modules().await.media;
    media.fetch(&channel, &contract).await.unwrap();
    page.list.until(are(&[Remote, Transferring])).await;
    server.stop_files_after(None);
    page.list.until(are(&[Remote, Local])).await;

    // Also when all of them are looked at again.
    let mut late = List::of(page.files.list()).await;
    let nickname = Some("爱丽丝".to_owned());
    let hers = two.alice.opens(&two.id).await;
    hers.set_nickname(nickname.clone()).await.unwrap();
    let are_hers = |files: &[MessageView]| files.iter().all(|file| file.sender.as_ref().unwrap().name == nickname);
    let files = late.until(are_hers).await;
    assert!(are(&[Remote, Local])(files));
}

/// The operator of the server deletes files that somebody reported. What is
/// not encrypted is gone on every phone, and whoever uploaded it still sees
/// where it was, to ask why. What is encrypted stays, and says so.
#[tokio::test]
async fn whoever_uploaded_a_file_sees_that_the_operator_deleted_it() {
    let two = Two::meet_in("files").await;
    let mut to_her = Page::of(&two.alice, &two.id).await;
    let mut to_him = Page::of(&two.bob, &two.id).await;
    let mut events = Vec::new();
    for name in ["章程.pdf", "合同.pdf"] {
        events.push(two.alice.sends(&two.room, file(name)).await);
    }
    for page in [&mut to_her, &mut to_him] {
        page.lists(&["合同.pdf", "章程.pdf"]).await;
    }
    two.world
        .server
        .delete_message(&two.room, &events[0], None, None)
        .unwrap();
    let is_marked = |files: &[MessageView]| files.iter().map(|file| file.deleted_by_operator).eq([false, true]);
    for page in [&mut to_her, &mut to_him] {
        let files = page.list.until(is_marked).await;
        assert_eq!(names(files), ["合同.pdf", "章程.pdf"]);
    }

    for app in [&two.alice, &two.bob] {
        let mut deleted = app.gets(&two.room, &events[1]).await;
        deleted.recall(RecalledBy::Operator);
        app.keeps(&deleted).await;
    }
    to_him.lists(&["章程.pdf"]).await;
    to_her.lists(&["deleted", "章程.pdf"]).await;
    // An admin who does the same leaves nothing to ask.
    let mut deleted = two.alice.gets(&two.room, &events[0]).await;
    deleted.recall(RecalledBy::Admin);
    two.alice.keeps(&deleted).await;
    to_her.lists(&["deleted"]).await;
}

/// Nobody can tell what is in a message until its key is there.
#[tokio::test]
async fn a_message_without_its_key_may_be_a_file() {
    let two = Two::meet_in("files").await;
    let mut page = Page::of(&two.bob, &two.id).await;
    let (server, bob) = (&two.world.matrix, UserId::new(two.bob.user.clone()));
    server.delay_room_keys(&two.room, &bob).unwrap();
    for content in [text(), file("章程.pdf")] {
        two.alice.sends(&two.room, content).await;
    }
    page.lists(&["unreadable"; 2]).await;
    let reason = UnreadableReason::NotThereYet;
    assert_eq!(page.list.now()[0].content, MessageContent::Unreadable { reason });
    server.deliver_room_keys(&two.room, &bob).unwrap();
    page.lists(&["章程.pdf"]).await;
}

/// The app shows of such a message only its text, if it is one.
#[tokio::test]
async fn a_message_that_nobody_vouches_for_may_be_a_file() {
    let two = Two::meet_in("files").await;
    let mut page = Page::of(&two.bob, &two.id).await;
    for content in [text(), file("章程.pdf")] {
        let event = two.alice.sends(&two.room, content).await;
        let message = two.bob.gets(&two.room, &event).await;
        two.bob.keeps(&doubted(message, Doubt::NotEncrypted)).await;
    }
    page.lists(&["unvouched"]).await;
    assert_eq!(page.list.now()[0].sender, None);
}

/// Alice shares so many files while Bob's phone is off. It gets the latest
/// ones then, and knows that others are missing. Gives the names of all, the
/// latest first.
async fn misses(two: &Two, count: usize) -> Vec<String> {
    two.bob.has_network(false).await;
    let names: Vec<String> = (1..=count).rev().map(|number| number.to_string()).collect();
    let mut last = None;
    for name in names.iter().rev() {
        last = Some(two.alice.sends(&two.room, file(name)).await);
    }
    two.bob.has_network(true).await;
    two.bob.gets(&two.room, &last.unwrap()).await;
    names
}

fn each(names: &[String]) -> Vec<&str> {
    names.iter().map(String::as_str).collect()
}

/// The list has all of them without anybody asking, also when they come in
/// several parts.
#[tokio::test]
async fn older_files_come_by_themselves() {
    let two = Two::meet_in("files").await;
    let all = misses(&two, 130).await;
    let mut page = Page::of(&two.bob, &two.id).await;
    page.lists(&each(&all)).await;
    page.is_complete().await;
}

/// The user looks at the latest ones first.
#[tokio::test]
async fn the_latest_of_what_is_missing_comes_first() {
    let two = Two::meet_in("files").await;
    for _ in 0..2 {
        misses(&two, 20).await;
    }
    let mut page = Page::of(&two.bob, &two.id).await;
    page.is_complete().await;
    assert_eq!(page.list.now().len(), 40);
    let bob = UserId::new(two.bob.user.clone());
    let pages = two.world.matrix.pages_of(&two.room, &bob).unwrap();
    let (archive, channel) = (two.bob.modules().await.archive, ConversationId::of_channel(&two.room));
    let mut latest = Vec::new();
    // Some have none of them: the server says that there is no more with an
    // answer that has nothing, and members came before the first file.
    for page in &pages {
        for event in page.iter().rev() {
            if let Some(file) = archive.message_of_event(&channel, event).await.unwrap() {
                latest.push(file.timestamp);
                break;
            }
        }
    }
    assert!(
        latest.len() >= 2 && latest.is_sorted_by(|one, next| one > next),
        "{latest:?}"
    );
}

#[tokio::test]
async fn older_files_come_once_the_server_can_be_reached() {
    let two = Two::meet_in("files").await;
    let all = misses(&two, 30).await;
    two.world.server.set_reachable(false);
    two.bob.has_network(false).await;
    let mut page = Page::of(&two.bob, &two.id).await;
    page.lists(&each(&all[..10])).await;
    page.fails().await;
    // It tries again when somebody comes to look.
    page.state.mark_unchanged();
    let mut late = List::of(page.files.list()).await;
    assert_eq!(names(late.now()), each(&all[..10]));
    let tries = timeout(&SystemClock, Duration::from_secs(10), page.state.changed());
    tries.await.expect("it does not try").unwrap();
    page.fails().await;

    two.world.server.set_reachable(true);
    two.bob.has_network(true).await;
    page.lists(&each(&all)).await;
    page.is_complete().await;
}

/// The server has too much to do for it, while everything else goes on.
#[tokio::test]
async fn the_server_is_asked_again_after_a_while() {
    let two = Two::meet_in("files").await;
    let all = misses(&two, 30).await;
    let mut connection = two.bob.phone.core.online.connection();
    let is_connected = connection.wait_for(|now| *now == Connection::Connected);
    is_connected.await.unwrap();
    let (server, clock) = (&two.world.matrix, &two.world.clock);
    let error = UsirError::new(ErrorKind::Unavailable, "M_UNKNOWN", "too much to do");
    server.fail_gaps(Some(error.clone()));
    let mut page = Page::of(&two.bob, &two.id).await;
    let older = OlderFiles::Failed { error };
    page.is(|state| state.older == older).await;

    // The app does not hear of a try that nobody asked for, and neither that
    // the server only wants a pause.
    page.state.mark_unchanged();
    let stays = async || {
        SystemClock.sleep(Duration::from_millis(100)).await;
        assert!(!page.state.has_changed().unwrap());
    };
    stays().await;
    clock.advance(Duration::from_secs(10));
    stays().await;
    let pause = UsirError {
        retry_after_ms: Some(30_000),
        ..UsirError::new(ErrorKind::RateLimited, M_LIMIT_EXCEEDED, "a pause")
    };
    server.fail_gaps(Some(pause));
    clock.advance(Duration::from_secs(10));
    stays().await;
    server.fail_gaps(None);
    for seconds in [10, 19] {
        clock.advance(Duration::from_secs(seconds));
        stays().await;
    }
    clock.advance(Duration::from_secs(1));
    page.lists(&each(&all)).await;
    page.is_complete().await;
}

/// Synapse forgets after a while what it left out of a sync.
#[tokio::test]
async fn what_the_server_does_not_give_any_more_is_not_waited_for() {
    let two = Two::meet_in("files").await;
    two.alice.sends(&two.room, file("0")).await;
    let mut page = Page::of(&two.bob, &two.id).await;
    page.lists(&["0"]).await;
    page.is_complete().await;
    drop(page);
    let all = misses(&two, 30).await;
    two.world.matrix.refuse_gaps();
    let mut page = Page::of(&two.bob, &two.id).await;
    page.is_complete().await;
    assert_eq!(names(page.list.now()), [&each(&all[..10])[..], &["0"]].concat());
}

#[tokio::test]
async fn the_page_says_how_much_space_there_is() {
    let two = Two::meet_in("files").await;
    let (server, space) = (&two.world.server, named(&two.id).unwrap().space_id);
    server.set_file_limits(5000, 2000);
    let taken = |used_bytes| {
        let limit_bytes = 2000;
        let space = Some(FileSpace {
            used_bytes,
            limit_bytes,
        });
        move |state: &GroupFilesState| state.space == space
    };
    let mut page = Page::of(&two.bob, &two.id).await;
    page.is(taken(0)).await;
    let clock = &two.world.clock;
    let asks_after = |seconds| clock.next_deadline() == Some(clock.now().saturating_add(Duration::from_secs(seconds)));
    let note = two.alice.sends(&two.room, text()).await;
    two.bob.gets(&two.room, &note).await;
    SystemClock.sleep(Duration::from_millis(100)).await;
    assert!(!asks_after(2), "a text takes no space");

    // The server counts a file a moment after it has come.
    let event = two.alice.sends(&two.room, file("章程.pdf")).await;
    page.lists(&["章程.pdf"]).await;
    let counts = |claim_id: &str, size| {
        let sender = UserId::new(two.alice.user.clone());
        let mut file = file_of(&sender, claim_id, "files", size, Timestamp::from_millis(1));
        file.event_id = Some(event.clone());
        server.add_file(&space, file);
    };
    for (wait, used) in [(2, 1234), (8, 1300)] {
        for _ in 0..2000 {
            if asks_after(wait) {
                break;
            }
            SystemClock.sleep(Duration::from_millis(5)).await;
        }
        assert!(asks_after(wait), "nobody asks after {wait} seconds");
        counts(&wait.to_string(), if wait == 2 { 1234 } else { 66 });
        clock.advance(Duration::from_secs(wait));
        page.is(taken(used)).await;
    }
}

/// The server of an open community puts its members into the channels a
/// little later.
#[tokio::test]
async fn files_come_once_the_user_is_in_the_channel() {
    let world = World::new();
    let (alice, bob) = (App::of(&world, "alice").await, App::of(&world, "bob").await);
    let id = alice.creates("读书会", JoinMode::Open).await;
    let mut channels = alice.is_in(&id).await.channels.into_iter();
    let channel = channels.find(|channel| channel.kind == ChannelKind::Files);
    let room = RoomId::new(channel.unwrap().room_id.unwrap());
    for number in 0..30 {
        alice.sends(&room, file(&number.to_string())).await;
    }
    bob.api.join_community(id.clone()).await.unwrap();
    let mut page = Page::of(&bob, &id).await;
    assert_eq!(page.list.now(), []);
    page.is(|state| state.older == OlderFiles::Loading && state.space.is_some())
        .await;
    let user = UserId::new(bob.user.clone());
    world.matrix.force_join(&room, &user).unwrap();
    page.list.until(|files| files.len() == 30).await;
    page.is_complete().await;
}

/// The phone shows what it has kept. Nobody can get the others any more.
#[tokio::test]
async fn without_a_login_the_files_stay_in_the_list() {
    let two = Two::meet_in("files").await;
    let all = misses(&two, 30).await;
    let mut hers = Page::of(&two.alice, &two.id).await;
    hers.lists(&each(&all)).await;
    two.world.server.set_reachable(false);
    let mut page = Page::of(&two.bob, &two.id).await;
    page.fails().await;

    two.bob.phone.auth.log_out(true).await.unwrap();
    let error = UsirError::no_session();
    let is_over = |state: &GroupFilesState| state.older == OlderFiles::Failed { error: error.clone() };
    page.is(is_over).await;
    let mut late = Page::of(&two.bob, &two.id).await;
    late.is(is_over).await;
    for list in [&mut page.list, &mut late.list] {
        assert_eq!(names(list.now()), each(&all[..10]));
    }
    // Hers keeps nothing.
    two.alice.phone.auth.log_out(false).await.unwrap();
    hers.lists(&[]).await;
    hers.is(is_over).await;
}
