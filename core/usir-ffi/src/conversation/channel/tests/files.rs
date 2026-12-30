// SPDX-License-Identifier: AGPL-3.0-only

//! The files of messages, from what a message says about one to what the app
//! gets of it.

use std::fs;
use std::sync::atomic::{AtomicU32, Ordering};

use tempfile::TempDir;
use usir_core::backup_files::BackupFile;
use usir_media::codes::NOT_AS_SENT;
use usir_media::picture::Picture;
use usir_testkit::matrix::FakeMatrix;
use usir_types::archive::Marks;
use usir_types::error::codes::CLOSED;
use usir_types::media::MediaUri;

use super::*;
use crate::api::conversation::{AttachmentState, Conversation, ForwardTarget};
use crate::api::task::TaskProgress;
use crate::backup::tests::PASSWORD;
use crate::conversation::files::{Files, Origin};
use crate::conversation::forward;
use crate::conversation::tests::png;

const MOVING: &[u8] = include_bytes!("../../../../../usir-media/tests/files/pictures/camera-moves.gif");

/// Somebody with a channel open, and somewhere for the files that they save.
struct Reader {
    world: World,
    alice: App,
    channel: Channel,
    pane: Pane,
    dir: TempDir,
}

impl Reader {
    async fn new() -> Self {
        let world = World::new();
        let alice = App::of(&world, "alice").await;
        let id = alice.creates("读书会").await;
        let channel = alice.channel(&id, "general").await;
        let pane = Pane::of(&channel, WindowStart::Latest).await;
        Self {
            world,
            alice,
            channel,
            pane,
            dir: tempfile::tempdir().unwrap(),
        }
    }

    fn files(&self) -> Files<'_> {
        Files {
            core: &self.alice.phone.core,
            conversation: self.channel.conversation(),
            origin: Origin::Server,
        }
    }

    /// Puts a file on the server of somebody else, and gives its address.
    fn upload(&self, name: &str, file: &[u8]) -> String {
        let uri = format!("mxc://other.test/{name}");
        self.world.matrix.put_file(&MediaUri::parse(&uri).unwrap(), file);
        uri
    }

    /// The message `$n` with a file at `uri` comes, for which `kind` stands.
    async fn hears(&self, n: i64, kind: &str, uri: &str, info: Value) {
        let mut content = json!({ "msgtype": kind, "body": "a", "url": uri, "info": info });
        if kind == "m.audio" {
            content["org.matrix.msc3245.voice"] = json!({});
        }
        let ada = UserId::new("@ada:other.test");
        let came = message(&self.channel, n, &ada, content);
        self.alice.has(&self.channel, vec![came], 0).await;
    }

    /// Waits until the file of the message `$n` is there.
    async fn finds(&mut self, n: i64, state: AttachmentState) {
        self.pane.shows(&id(n), is(state)).await;
    }

    async fn finds_so(&mut self, n: i64, so: impl Fn(&AttachmentState) -> bool) {
        self.pane.shows(&id(n), has_file(so)).await;
    }

    /// Fetches the file of the message `$n`.
    async fn gets(&mut self, n: i64) {
        self.files().download(id(n)).await.unwrap();
        self.finds(n, AttachmentState::Local).await;
    }

    /// Saves the file of the message `$n`, and gives what is there then.
    async fn saves(&self, n: i64) -> Result<Vec<u8>, UsirError> {
        let path = self.dir.path().join(n.to_string());
        let saved = self.files().export(id(n), path.to_string_lossy().into_owned()).await;
        saved.map(|()| fs::read(path).unwrap())
    }
}

fn id(n: i64) -> String {
    format!("${n}")
}

/// Whether the file of a message is `so`.
fn has_file(so: impl Fn(&AttachmentState) -> bool) -> impl Fn(&MessageView) -> bool {
    move |view| match &view.content {
        MessageContent::Image { file, .. } | MessageContent::Voice { file, .. } | MessageContent::File { file } => {
            so(&file.state)
        }
        _ => false,
    }
}

fn is(state: AttachmentState) -> impl Fn(&MessageView) -> bool {
    has_file(move |now| *now == state)
}

fn code<T>(result: Result<T, UsirError>) -> String {
    result.err().expect("an error").code
}

/// Whoever sends on what has a file needs that first, and hears why it does
/// not go when it does not come.
#[tokio::test]
async fn a_file_comes_before_it_goes_on() {
    let mut reader = Reader::new().await;
    let server = reader.world.matrix.clone();
    let uri = reader.upload("plan", &[7; 2 * FakeMatrix::PIECE]);
    reader.hears(1, "m.file", &uri, json!({})).await;
    let community_id = reader.channel.place.community.id();
    let core = reader.alice.phone.core.clone();
    let there = reader.alice.channel(&community_id, "announcements").await;
    let mut there = Pane::of(&there, WindowStart::Latest).await;
    let goes = async || {
        let to = ForwardTarget::Channel {
            community_id: community_id.clone(),
            key: "announcements".to_owned(),
        };
        let goes = forward(&core, &reader.channel, "$1", to);
        reader.world.meanwhile(Duration::from_millis(50), goes).await
    };

    let refused = UsirError::new(ErrorKind::Forbidden, "M_FORBIDDEN", "not for you");
    server.fail_files(Some(refused.clone()));
    assert_eq!(goes().await, Err(refused));
    server.fail_files(None);

    // It does not come any more once the user has stopped it.
    server.stop_files_after(Some(1));
    let stops = async {
        reader.pane.shows("$1", is(AttachmentState::Transferring)).await;
        let cancel = Files {
            core: &core,
            conversation: reader.channel.conversation(),
            origin: Origin::Server,
        };
        cancel.cancel(id(1)).await.unwrap();
    };
    let (gone, ()) = tokio::join!(goes(), stops);
    assert_eq!(code(gone), NOT_FOUND);
    server.stop_files_after(None);
    assert!(there.items.shows(|_| true).await.is_empty());

    goes().await.unwrap();
    let is_there = |items: &Vec<TimelineItem>| match &items[..] {
        [TimelineItem::Message { message }] => is(AttachmentState::Local)(message),
        _ => false,
    };
    there.items.shows(is_there).await;
    reader.finds(1, AttachmentState::Local).await;
}

/// The operator of the server deletes messages that the phone keeps. Their
/// files are not on the server any more, so there is nothing to try.
#[tokio::test]
async fn the_file_of_what_the_operator_deleted_is_gone() {
    let mut reader = Reader::new().await;
    for n in [1, 2] {
        let uri = reader.upload(&id(n)[1..], b"what is in it");
        reader.hears(n, "m.file", &uri, json!({})).await;
        reader.finds(n, AttachmentState::Remote).await;
    }
    reader.gets(2).await;
    let mut deleted = Vec::new();
    for n in [1, 2] {
        let mut message = reader.channel.message(&id(n)).await.unwrap();
        assert!(message.set_marks(&Marks {
            deleted_by_operator: true,
            ..message.marks()
        }));
        deleted.push(message);
    }
    reader.alice.has(&reader.channel, deleted, 0).await;
    reader.finds(1, AttachmentState::Gone).await;
    reader.finds(2, AttachmentState::Local).await;
}

/// The server has not kept a file, and then the same message comes again with
/// one that it has.
#[tokio::test]
async fn a_file_that_was_gone_can_be_elsewhere() {
    let mut reader = Reader::new().await;
    reader.hears(1, "m.file", "mxc://other.test/first", json!({})).await;
    reader.files().download(id(1)).await.unwrap();
    reader.finds(1, AttachmentState::Gone).await;
    let files = reader.files();
    let comes = reader.world.meanwhile(Duration::from_millis(50), files.here(id(1)));
    assert_eq!(code(comes.await), NOT_FOUND);

    let mut message = reader.channel.message(&id(1)).await.unwrap();
    message.content["url"] = json!(reader.upload("second", b"what is in it"));
    reader.alice.has(&reader.channel, vec![message], 0).await;
    reader.finds(1, AttachmentState::Remote).await;
    reader.gets(1).await;
}

#[tokio::test]
async fn an_image_comes_when_the_user_opens_it() {
    let mut reader = Reader::new().await;
    let (small, mut whole) = (png(300, 200), png(3000, 2000));
    whole.resize(5 * FakeMatrix::PIECE, 7);
    let info = json!({
        "mimetype": "image/png",
        "size": whole.len(),
        "w": 3000,
        "h": 2000,
        "thumbnail_url": reader.upload("small", &small),
        "thumbnail_info": { "size": small.len() },
    });
    let uri = reader.upload("whole", &whole);
    reader.hears(1, "m.image", &uri, info).await;

    // In the list it shows small, and that is all that comes by itself.
    reader.finds(1, AttachmentState::Remote).await;
    assert_eq!(reader.files().thumbnail(id(1)).await.unwrap(), small);
    assert_eq!(code(reader.files().media(id(1)).await), NOT_FOUND);
    assert_eq!(code(reader.saves(1).await), NOT_FOUND);
    assert_eq!(fs::read_dir(reader.dir.path()).unwrap().count(), 0);

    // On its way it can be stopped.
    let step = Duration::from_millis(50);
    reader.world.matrix.stop_files_after(Some(2));
    reader.files().download(id(1)).await.unwrap();
    reader.finds(1, AttachmentState::Transferring).await;
    let mut progress = Screen::of(reader.files().progress(id(1)));
    let part = TaskProgress {
        done: 2 * FakeMatrix::PIECE as u64,
        total: Some(whole.len() as u64),
        stage: "download".to_owned(),
    };
    let comes = progress.shows(|now| *now == part);
    reader.world.meanwhile(step, comes).await;
    reader.files().cancel(id(1)).await.unwrap();
    reader.finds(1, AttachmentState::Remote).await;
    let last = reader.world.meanwhile(step, progress.ends()).await;
    assert_eq!(last, Some(part));
    assert_eq!(Screen::of(reader.files().progress(id(1))).ends().await, None);

    reader.world.matrix.stop_files_after(None);
    reader.gets(1).await;
    assert!(reader.files().media(id(1)).await.unwrap() == whole);
    assert!(reader.saves(1).await.unwrap() == whole);
    // What is there already nobody writes over.
    assert!(reader.saves(1).await.is_err());
    assert!(fs::read(reader.dir.path().join("1")).unwrap() == whole);

    let mut taken_back = reader.channel.message("$1").await.unwrap();
    taken_back.recall(RecalledBy::Sender);
    reader.alice.has(&reader.channel, vec![taken_back], 0).await;
    let is_gone = |view: &MessageView| matches!(view.content, MessageContent::Recalled { .. });
    reader.pane.shows("$1", is_gone).await;
    for gone in [
        code(reader.files().thumbnail(id(1)).await),
        code(reader.files().media(id(1)).await),
        code(reader.files().download(id(1)).await),
    ] {
        assert_eq!(gone, NOT_FOUND);
    }
}

/// Whoever sent it did not make it smaller for the list.
#[tokio::test]
async fn an_image_without_a_small_version_gets_one() {
    let mut reader = Reader::new().await;
    let uri = reader.upload("moving", MOVING);
    // It does not say how large it is.
    reader.hears(1, "m.image", &uri, json!({})).await;
    assert_eq!(code(reader.files().thumbnail(id(1)).await), UNSUPPORTED);
    reader.finds(1, AttachmentState::Remote).await;
    reader.gets(1).await;
    let small = reader.files().thumbnail(id(1)).await.unwrap();
    assert!(Picture::of(&small).unwrap().is_small());
    assert!(reader.files().media(id(1)).await.unwrap() == MOVING);

    // Another one that is not large comes by itself.
    reader.hears(2, "m.image", &uri, json!({ "size": MOVING.len() })).await;
    assert_eq!(reader.files().thumbnail(id(2)).await.unwrap(), small);
    reader.finds(2, AttachmentState::Local).await;
}

/// Nobody can do anything about an image that needs a network: it comes by
/// itself once there is one. With a network the user can try again.
#[tokio::test]
async fn an_image_waits_for_a_connection() {
    let reader = Reader::new().await;
    let small = png(30, 20);
    for (n, name) in [(1, "a"), (2, "b")] {
        let uri = reader.upload(name, &small);
        reader.hears(n, "m.image", &uri, json!({ "size": small.len() })).await;
    }
    let (server, clock) = (&reader.world.matrix, &reader.world.clock);
    let (step, a_minute) = (Duration::from_millis(500), Duration::from_mins(1));
    let files = reader.files();
    let mut connection = reader.alice.phone.core.online.connection();

    // There is one, and the server is busy.
    server.fail_files(Some(UsirError::new(ErrorKind::Unavailable, "M_UNKNOWN", "busy")));
    let failed = reader.world.meanwhile(step, files.thumbnail(id(1))).await;
    assert_eq!(code(failed), "M_UNKNOWN");
    server.fail_files(None);

    for (n, has_network) in [(1, false), (2, true)] {
        match has_network {
            false => reader.alice.has_network(false).await,
            true => {
                reader.world.server.set_reachable(false);
                let is_noticed = connection.wait_for(|now| *now == Connection::ServerUnreachable);
                drop(reader.world.meanwhile(step, is_noticed).await.unwrap());
            }
        }
        let mut comes = Box::pin(files.thumbnail(id(n)));
        let waits = async {
            tokio::select! {
                it = &mut comes => panic!("{it:?}"),
                () = clock.sleep(a_minute) => {}
            }
        };
        reader.world.meanwhile(step, waits).await;
        // What never comes does not wait for it.
        assert_eq!(code(files.thumbnail(id(9)).await), NOT_FOUND);
        match has_network {
            false => reader.alice.has_network(true).await,
            true => reader.world.server.set_reachable(true),
        }
        assert_eq!(reader.world.meanwhile(step, comes).await.unwrap(), small);
    }
}

#[tokio::test]
async fn a_file_that_does_not_come_says_why() {
    let mut reader = Reader::new().await;
    let uri = reader.upload("a", b"text");
    for (n, uri) in [(1, &*uri), (2, "mxc://other.test/lost"), (3, "none")] {
        reader.hears(n, "m.file", uri, json!({ "size": 4 })).await;
    }
    let refused = UsirError::new(ErrorKind::Forbidden, codes::M_FORBIDDEN, "not for you");
    reader.world.matrix.fail_files(Some(refused.clone()));
    reader.files().download(id(1)).await.unwrap();
    reader.finds(1, AttachmentState::Failed { error: refused }).await;
    reader.world.matrix.fail_files(None);
    reader.gets(1).await;

    // The server has it no more, or there is none that has it.
    reader.finds(2, AttachmentState::Remote).await;
    reader.files().download(id(2)).await.unwrap();
    reader.finds(2, AttachmentState::Gone).await;
    reader.finds(3, AttachmentState::Gone).await;
    assert_eq!(code(reader.files().download(id(3)).await), NOT_FOUND);
    assert_eq!(code(reader.files().download(id(4)).await), NOT_FOUND);

    // It is another one than the sender has sent.
    let uri = reader.upload("b", b"longer");
    reader.hears(5, "m.file", &uri, json!({ "size": 4 })).await;
    reader.files().download(id(5)).await.unwrap();
    let is_another =
        |state: &AttachmentState| matches!(state, AttachmentState::Failed { error } if error.code == NOT_AS_SENT);
    let finds = async { reader.finds_so(5, is_another).await };
    finds.await;
}

/// The app unpacks an image, whatever the sender says about it. All else it
/// gets as a file.
#[tokio::test]
async fn the_app_gets_only_what_it_can_show() {
    let mut reader = Reader::new().await;
    let large = png(20_000, 20_000);
    let files: [(&str, &[u8]); 4] = [
        ("m.image", b"no image"),
        ("m.image", &large),
        ("m.file", b"a text"),
        ("m.audio", b"a voice"),
    ];
    for (n, (kind, file)) in (1..).zip(files) {
        let uri = reader.upload(&n.to_string(), file);
        reader
            .hears(n, kind, &uri, json!({ "size": file.len(), "w": 40, "h": 40 }))
            .await;
        reader.gets(n).await;
        assert_eq!(reader.saves(n).await.unwrap(), file);
        let media = reader.files().media(id(n)).await;
        match kind {
            "m.audio" => assert_eq!(media.unwrap(), file),
            _ => assert_eq!(code(media), INVALID_INPUT),
        }
    }
    let hello = message(&reader.channel, 9, &reader.alice.user, text("Hello"));
    reader.alice.has(&reader.channel, vec![hello], 0).await;
    assert_eq!(code(reader.files().media(id(9)).await), INVALID_INPUT);
    assert_eq!(code(reader.files().media(id(10)).await), NOT_FOUND);
}

/// While a backup is taken in nothing comes. An image waits until that is
/// over.
#[tokio::test]
async fn files_rest_with_everything_else() {
    let mut reader = Reader::new().await;
    let small = png(30, 20);
    for (n, name) in [(1, "here"), (2, "there")] {
        let uri = reader.upload(name, &small);
        reader.hears(n, "m.image", &uri, json!({ "size": small.len() })).await;
    }
    assert_eq!(reader.files().thumbnail(id(1)).await.unwrap(), small);
    reader.world.matrix.stop_files_after(Some(0));
    reader.files().download(id(2)).await.unwrap();
    reader.finds(2, AttachmentState::Transferring).await;
    let mut progress = Box::pin(Screen::of(reader.files().progress(id(2))).ends());

    let path = reader.alice.phone.writes_a_backup("a.usir").await;
    let backup = BackupFile::open(path.into(), PASSWORD).await.unwrap();
    let online = &reader.alice.phone.core.online;
    let agreed = online.backup_origin(backup.front()).await.unwrap();
    let import = online.for_import(Arc::new(backup), Some(agreed), true).unwrap();
    // It has a thread of its own, and stands still there once it has taken in
    // the first piece.
    let (stands, mut stood) = tokio::sync::mpsc::unbounded_channel();
    let (goes_on, may_go_on) = std::sync::mpsc::channel::<()>();
    let (steps, may_go_on) = (AtomicU32::new(0), Mutex::new(may_go_on));
    let step = move |_| {
        if steps.fetch_add(1, Ordering::Relaxed) == 1 {
            stands.send(()).unwrap();
            // Until the other end is gone.
            let _ = lock(&may_go_on).recv();
        }
        Ok(())
    };
    let runtime = tokio::runtime::Handle::current();
    let import = tokio::task::spawn_blocking(move || runtime.block_on(import.run(step)));
    stood.recv().await.unwrap();
    assert_eq!(reader.files().thumbnail(id(1)).await.unwrap(), small);
    assert_eq!(reader.files().media(id(1)).await.unwrap(), small);
    assert_eq!(code(reader.files().download(id(2)).await), CLOSED);
    let there = reader.files();
    let mut comes = Box::pin(there.thumbnail(id(2)));
    for _ in 0..20 {
        assert!(futures::poll!(&mut comes).is_pending() && futures::poll!(&mut progress).is_pending());
        // Once this has been read, so has what the two look for.
        there.media(id(1)).await.unwrap();
    }
    reader.world.matrix.stop_files_after(None);
    drop(goes_on);
    import.await.unwrap().unwrap();
    assert_eq!(comes.await.unwrap(), small);
    assert!(
        reader
            .world
            .meanwhile(Duration::from_millis(50), progress)
            .await
            .is_some()
    );
    reader.finds(2, AttachmentState::Local).await;
}

#[tokio::test]
async fn without_a_login_the_files_that_are_here_stay() {
    let mut reader = Reader::new().await;
    let small = png(30, 20);
    for (n, name) in [(1, "here"), (2, "there")] {
        let uri = reader.upload(name, &small);
        reader.hears(n, "m.image", &uri, json!({ "size": small.len() })).await;
    }
    reader.gets(1).await;
    reader.alice.phone.auth.log_out(true).await.unwrap();
    reader.finds(1, AttachmentState::Local).await;
    reader.finds(2, AttachmentState::Remote).await;
    assert_eq!(reader.files().thumbnail(id(1)).await.unwrap(), small);
    assert_eq!(reader.files().media(id(1)).await.unwrap(), small);
    assert_eq!(reader.saves(1).await.unwrap(), small);
    assert_eq!(code(reader.files().thumbnail(id(2)).await), NO_SESSION);
    assert_eq!(code(reader.files().download(id(2)).await), NO_SESSION);
    assert_eq!(code(reader.files().cancel(id(2)).await), NO_SESSION);
    assert_eq!(Screen::of(reader.files().progress(id(2))).ends().await, None);

    reader.alice.phone.auth.log_out(false).await.unwrap();
    for gone in [
        code(reader.files().thumbnail(id(1)).await),
        code(reader.files().download(id(1)).await),
    ] {
        assert_eq!(gone, NO_SESSION);
    }
    assert_eq!(code(reader.files().media(id(1)).await), NOT_FOUND);
}

/// Whoever closes the page does not stop a file, and what waits for one does
/// not keep the conversation on the screen.
#[tokio::test]
async fn a_file_comes_after_the_page_has_closed() {
    let mut reader = Reader::new().await;
    let small = png(30, 20);
    let uri = reader.upload("a", &small);
    reader.hears(1, "m.image", &uri, json!({ "size": small.len() })).await;
    let place = reader.channel.place.clone();
    let core = reader.alice.phone.core.clone();
    reader.channel.close();
    assert!(!core.is_on_screen(&place.room));

    let page = Channel::open(core.clone(), place.community, place.key).await.unwrap();
    let page = Arc::new(Conversation::new(core.clone(), Arc::new(page)));
    assert!(core.is_on_screen(&place.room));
    reader.world.matrix.stop_files_after(Some(0));
    let shows = tokio::spawn({
        let page = page.clone();
        async move { page.thumbnail(id(1)).await }
    });
    reader.finds(1, AttachmentState::Transferring).await;
    page.close();
    drop(page);
    assert!(!core.is_on_screen(&place.room) && !shows.is_finished());
    reader.world.matrix.stop_files_after(None);
    assert_eq!(shows.await.unwrap().unwrap(), small);
    reader.finds(1, AttachmentState::Local).await;
}
