// SPDX-License-Identifier: AGPL-3.0-only

//! The user has the old phone and the new one side by side.

use std::sync::Mutex;

use futures::StreamExt;
use futures::stream::BoxStream;
use tokio::task::AbortHandle;
use usir_types::identity::Unsealed;
use usir_types::verification::{DeviceVerification, Emoji, VerificationRequest, VerificationState};
use usir_types::{ErrorKind, IdentityProvider, RoomId, error};

use super::security::Heard;
use super::*;

/// What a phone shows of a verification.
struct Page {
    verification: Arc<dyn DeviceVerification>,
    shown: Arc<Mutex<Vec<VerificationState>>>,
    /// What listens to it.
    listens: AbortHandle,
}

impl Page {
    fn of(verification: Arc<dyn DeviceVerification>) -> Self {
        let shown = Arc::new(Mutex::new(Vec::new()));
        let (states, mut stream) = (Arc::clone(&shown), verification.states());
        let listens = tokio::spawn(async move {
            while let Some(state) = stream.next().await {
                states.lock().unwrap().push(state);
            }
        });
        Self {
            verification,
            shown,
            listens: listens.abort_handle(),
        }
    }

    #[track_caller]
    fn shows(&self, state: impl Fn(VerificationState) -> bool) -> impl Future<Output = ()> {
        eventually(move || self.shown.lock().unwrap().last().is_some_and(|last| state(*last)))
    }

    async fn emoji(&self) -> Emoji {
        self.shows(|state| matches!(state, VerificationState::Compare(_))).await;
        match self.verification.state() {
            VerificationState::Compare(emoji) => emoji,
            state => panic!("{state:?}"),
        }
    }
}

/// The phone that has the account, what it is asked, and a new one that has
/// just logged in.
async fn two_phones(world: &World) -> (App, BoxStream<'static, Vec<VerificationRequest>>, App) {
    let old = App::set_up_with_password(world, ALICE).await;
    let mut asked = old.online.verification_requests();
    assert_eq!(asked.next().await.unwrap(), []);
    let new = App::open(world, Phone::new(world)).await;
    world.log_in(&new.account, ALICE).await.unwrap();
    new.shows(Connection::Connected).await;
    (old, asked, new)
}

/// The one that asks.
async fn one(asked: &mut BoxStream<'static, Vec<VerificationRequest>>) -> VerificationRequest {
    let requests: [_; 1] = asked.next().await.unwrap().try_into().unwrap();
    let [request] = requests;
    request
}

/// The new phone has what the old one has then, and the user has nothing to
/// type.
#[tokio::test]
async fn the_old_phone_gives_the_new_one_the_keys() {
    let world = World::new();
    let (old, mut asked, new) = two_phones(&world).await;
    let message = old.write_message(&world).await;
    let heard = Heard::by(&new);
    heard.is(|now| now.encryption == Encryption::NotHeld).await;

    let hers = Page::of(new.online.request_verification().await.unwrap());
    let request = one(&mut asked).await;
    assert_eq!(request.device_id, new.login().device_id);
    let his = Page::of(old.online.accept_verification(&request.id).await.unwrap());
    assert_eq!(asked.next().await.unwrap(), []);
    assert_eq!(hers.emoji().await, his.emoji().await);
    // What the old phone gives last, it gives while the app listens there.
    // The new one is not done without it.
    his.listens.abort();
    for page in [&hers, &his] {
        page.verification.confirm(true).await.unwrap();
    }
    heard.is(|now| now.encryption == Encryption::Ready).await;
    all_rest().await;
    assert_eq!(hers.verification.state(), VerificationState::WaitingForOther);
    let his = Page::of(his.verification);
    for page in [&hers, &his] {
        page.shows(|state| state == VerificationState::Done).await;
    }
    // The new phone opens what the old one has sealed.
    let (ctx, room) = ("usir:dm-peer:v1", RoomId::new("!chat"));
    let record = json!({ "room_id": room });
    let [gave, got] = [old.modules().await.identity, new.modules().await.identity];
    let sealed = gave.seal(ctx, &room, &record).await.unwrap();
    assert_eq!(got.unseal(ctx, &room, &sealed).await.unwrap(), Unsealed::Record(record));
    drop((gave, got));

    let room_keys = new.online.restore_from_server(None).await.unwrap();
    assert_eq!(room_keys.await.unwrap(), Some(1));
    assert!(new.reads(&message).await);
}

#[tokio::test]
async fn the_user_need_not_accept() {
    let world = World::new();
    let nobody = App::open(&world, Phone::new(&world)).await;
    assert_eq!(nobody.online.verification_requests().next().await.unwrap(), []);
    let refused = [
        nobody.online.request_verification().await.map(drop),
        nobody.online.accept_verification("1").await.map(drop),
        nobody.online.decline_verification("1").await,
    ];
    for result in refused {
        assert_eq!(result.unwrap_err().code, error::codes::NO_SESSION);
    }

    let (old, mut asked, new) = two_phones(&world).await;
    let hers = Page::of(new.online.request_verification().await.unwrap());
    let request = one(&mut asked).await;
    for _ in 0..2 {
        old.online.decline_verification(&request.id).await.unwrap();
    }
    assert_eq!(asked.next().await.unwrap(), []);
    hers.shows(|state| state == VerificationState::Ended { differed: false })
        .await;
    let gone = old.online.accept_verification(&request.id).await;
    assert_eq!(gone.map(drop).unwrap_err().kind, ErrorKind::NotFound);

    // What the user has not answered goes with the login.
    let _hers = new.online.request_verification().await.unwrap();
    one(&mut asked).await;
    old.account.log_out(true).await.unwrap();
    assert_eq!(asked.next().await.unwrap(), []);
}
