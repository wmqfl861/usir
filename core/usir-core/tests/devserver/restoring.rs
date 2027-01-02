// SPDX-License-Identifier: AGPL-3.0-only

//! A new phone gets back what the old one had: from the real server, with what
//! the user typed there, with the old phone beside it or with the 12 words of a
//! key identity, or from a backup file. What each of the parts does is tested with fakes
//! (`src/online/tests/{restoring,verifying,importing}.rs`); here is that the
//! messages of the account open.

use futures::StreamExt;
use futures::future::join;
use usir_community::Role;
use usir_core::account::Phase;
use usir_core::backup_files::BackupFile;
use usir_core::online::{Connection, Encryption};
use usir_security::backup::origin::Origin;
use usir_security::password::Password;
use usir_security::stored_key::StoredKey;
use usir_testkit::block_on;
use usir_types::clock::timeout;
use usir_types::verification::{DeviceVerification, Emoji, VerificationState};
use usir_types::{ErrorKind, RoomId};

use super::account::{Phone, stands};
use super::apps::{STEP, eventually};
use super::channels::text;
use super::keys::{logins, new_key};
use super::online::App;
use super::reset::log_in;
use super::*;

pub(super) const PASSWORD: &str = "a boat on the lake";

/// The messages of the old phone on the new one. Their keys came from the
/// backup or the old phone, so nobody vouches for who wrote them.
const RESTORED: [&str; 3] = ["…", "one, HandedOver", "two, HandedOver"];

/// The app on `phone`, on which `person` has just logged in.
pub(super) async fn app_of(phone: &Phone, server: &Arc<SynapseHarness>, person: &str) -> App {
    let app = App::open(phone).await;
    log_in(server, &logins(&app.account, server), person).await;
    app.shows(Connection::Connected).await;
    app
}

/// Two messages in a channel of `app`, whose key is in the key backup that
/// [`PASSWORD`] opens.
async fn has_written(app: &App, server: &SynapseHarness) -> (CommunityRef, RoomId) {
    app.has_set_up().await;
    app.online.set_recovery(PASSWORD).await.unwrap();
    writes_two(app, server).await
}

/// Two messages in a channel of `app`, whose key is in the key backup.
async fn writes_two(app: &App, server: &SynapseHarness) -> (CommunityRef, RoomId) {
    let community = app.create_community(JoinMode::Approval).await;
    app.has_community(&community, Role::Owner).await;
    let room = app.general(&community).await;
    app.writes(&room, text("one")).await;
    app.writes(&room, text("two")).await;
    app.comes_to(&room, &["one", "two"], 0).await;
    let login = app.account.state().login.unwrap();
    let token = login.device.matrix.session().unwrap().access_token;
    has_backed_up(server, &token).await;
    (community, room)
}

/// Waits until the key backup of the account that `token` belongs to has the
/// key of its messages, all of which are in one room.
pub(super) async fn has_backed_up(server: &SynapseHarness, token: &str) {
    eventually("the key of the messages is not in the key backup", async || {
        let backup = server.dev.get_json("/_matrix/client/v3/room_keys/version", token);
        backup.await.unwrap()["count"] == 1
    })
    .await;
}

/// Gives the emoji that a phone shows, once it is done.
async fn says_the_same(phone: Arc<dyn DeviceVerification>) -> Emoji {
    let (mut shown, mut states) = (None, phone.states());
    while let Some(state) = states.next().await {
        if let VerificationState::Compare(emoji) = state {
            shown = Some(emoji);
            phone.confirm(true).await.unwrap();
        }
    }
    assert_eq!(phone.state(), VerificationState::Done);
    shown.expect("the phone has shown them")
}

/// The user logs out on `old`, and the server has heard of it.
pub(super) async fn log_out(old: &App) {
    let login = old.account.state().login.unwrap();
    old.account.log_out(true).await.unwrap();
    eventually("the server still has the old phone", async || {
        let asked = login.server.takeover().await;
        asked.is_err_and(|refusal| refusal.is_login_over())
    })
    .await;
}

/// The user has logged out on the old phone, so the new one has the account at
/// once, and all of its messages before it has their keys.
#[test]
fn what_the_user_typed_opens_the_messages() {
    block_on(async {
        let server = Arc::new(SynapseHarness::new().await);
        let person = server.new_person();
        let (old_phone, new_phone) = (Phone::new(&server), Phone::new(&server));
        let old = app_of(&old_phone, &server, &person).await;
        let (community, room) = has_written(&old, &server).await;
        log_out(&old).await;

        let new = app_of(&new_phone, &server, &person).await;
        assert_eq!(stands(&new.account.state()).0, Phase::SignedIn);
        new.has_community(&community, Role::Owner).await;
        new.comes_to(&room, &["…", "KeyMissing", "KeyMissing"], 0).await;
        let refused = new.online.restore_from_server(Some("another boat")).await;
        assert_eq!(refused.err().unwrap().kind, ErrorKind::InvalidInput);
        let room_keys = new.online.restore_from_server(Some(PASSWORD)).await.unwrap();
        // The app has heard of it by now.
        let security = new.online.security().next().await.unwrap();
        assert_eq!(security.encryption, Encryption::Ready);
        assert_eq!(room_keys.await.unwrap(), Some(1));
        new.comes_to(&room, &RESTORED, 0).await;
        new.has_set_up().await;
    });
}

/// The old phone still has the account. The user compares what both show, and
/// has nothing to type.
#[test]
fn the_old_phone_opens_the_messages() {
    block_on(async {
        let server = Arc::new(SynapseHarness::new().await);
        let person = server.new_person();
        let (old_phone, new_phone) = (Phone::new(&server), Phone::new(&server));
        let old = app_of(&old_phone, &server, &person).await;
        let (community, room) = has_written(&old, &server).await;

        let new = app_of(&new_phone, &server, &person).await;
        assert_eq!(stands(&new.account.state()).0, Phase::TakeoverPending);
        let mut requests = old.online.verification_requests();
        let asks = new.online.request_verification().await.unwrap();
        let heard = async {
            loop {
                if let Some(request) = requests.next().await.unwrap().pop() {
                    return request;
                }
            }
        };
        let request = timeout(&SystemClock, STEP, heard).await;
        let request = request.expect("the old phone hears of the new one");
        let answers = old.online.accept_verification(&request.id).await.unwrap();
        let both = join(says_the_same(asks), says_the_same(answers));
        let (one, other) = timeout(&SystemClock, STEP, both).await.expect("the keys come");
        assert_eq!(one, other);

        let room_keys = new.online.restore_from_server(None).await.unwrap();
        // The new phone has seen the messages and asks the old one for their
        // key as well, now that it knows it. Either may bring it first.
        assert!(room_keys.await.unwrap().is_some());
        new.account.complete_takeover().await.unwrap();
        new.has_community(&community, Role::Owner).await;
        new.comes_to(&room, &RESTORED, 0).await;
        new.has_set_up().await;
    });
}

/// The old phone is lost. A key identity logs in with its words, and that is
/// all there is to type: they open what the server has of the account, too.
#[test]
fn the_words_open_the_messages() {
    block_on(async {
        let server = Arc::new(SynapseHarness::new().await);
        let name = server.address.name.clone();
        let (old_phone, new_phone) = (Phone::new(&server), Phone::new(&server));
        let old = App::open(&old_phone).await;
        let file = old_phone.dir.path().join("key.usir");
        let (_, words) = new_key(&old.account, &name, file).await;
        logins(&old.account, &server).register_key(None).await.unwrap();
        old.has_set_up().await;
        let (community, room) = writes_two(&old, &server).await;

        let new = App::open(&new_phone).await;
        let key = StoredKey::from_mnemonic(&words, &name).unwrap();
        logins(&new.account, &server).log_in_with_key(key).await.unwrap();
        assert_eq!(stands(&new.account.state()).0, Phase::TakeoverPending);
        new.account.complete_takeover().await.unwrap();
        new.has_community(&community, Role::Owner).await;
        new.comes_to(&room, &RESTORED, 0).await;
        new.has_set_up().await;
    });
}

/// The old phone is gone with all of its keys, and the user has typed nothing
/// there. The file has the keys, so messages open that the new phone had seen
/// before. It has the messages too, and the old phone knew who wrote them.
#[test]
fn a_backup_file_opens_the_messages() {
    block_on(async {
        let server = Arc::new(SynapseHarness::new().await);
        let person = server.new_person();
        let (old_phone, new_phone) = (Phone::new(&server), Phone::new(&server));
        let old = app_of(&old_phone, &server, &person).await;
        let (community, room) = has_written(&old, &server).await;
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("backup.usir");
        let backup = old.online.for_backup().await.unwrap();
        let password = Password::new(PASSWORD);
        let exported = backup
            .write(path.clone(), password, Arc::new(OsRng), |_| Ok(()))
            .await
            .unwrap();
        log_out(&old).await;

        let new = app_of(&new_phone, &server, &person).await;
        new.has_community(&community, Role::Owner).await;
        new.comes_to(&room, &["…", "KeyMissing", "KeyMissing"], 0).await;
        let file = BackupFile::open(path, PASSWORD).await.unwrap();
        let agreed = new.online.backup_origin(file.front()).await.unwrap();
        assert_eq!(agreed.1, Origin::Own);
        let import = new.online.for_import(Arc::new(file), Some(agreed), false).unwrap();
        let imported = import.run(|_| Ok(())).await.unwrap();
        assert_eq!(
            (imported.messages, imported.room_keys),
            (exported.messages, exported.room_keys)
        );
        new.has_community(&community, Role::Owner).await;
        new.comes_to(&room, &["…", "one", "two"], 0).await;
        // The keys of the account came along.
        new.has_set_up().await;
        new.writes(&room, text("three")).await;
    });
}
