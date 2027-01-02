// SPDX-License-Identifier: AGPL-3.0-only

//! The archive of a phone is damaged, and the app saves what is left of it.

use std::pin::pin;
use std::sync::mpsc;

use usir_types::archive::Window;
use usir_types::error::codes;
use usir_types::{AppLifecycle as _, Archive, ConversationId, JoinMode, Result, RoomId};

use super::channels::both_in_a_channel;
use super::modules::{TENTH, in_time, start_chat, takes};
use super::*;
use crate::SystemClock;
use crate::test_phone::{BOB, Gone};

const DAMAGED: (Phase, Option<Reason>) = (Phase::ArchiveUnavailable, Some(Reason::ArchiveDamaged));

/// Alice and Bob talk with each other, in a chat and in a channel.
pub(super) struct Talk {
    pub(super) world: World,
    pub(super) bob: App,
    pub(super) chat: ConversationId,
    pub(super) room: RoomId,
}

impl Talk {
    /// They have said something already.
    pub(super) async fn begins() -> (Self, App) {
        let world = World::new();
        let alice = App::set_up_with_password(&world, ALICE).await;
        Self::begins_with(world, alice).await
    }

    /// The same with the phone `alice`.
    pub(super) async fn begins_with(world: World, alice: App) -> (Self, App) {
        let bob = App::set_up(&world, BOB).await;
        let chat = start_chat(&alice, &bob).await;
        let room = both_in_a_channel(&world, &alice, &bob, JoinMode::Approval).await;
        let talk = Self { world, bob, chat, room };
        talk.goes_on(&alice, "one").await;
        talk.goes_on(&alice, "two").await;
        (talk, alice)
    }

    /// Each says something, and the other one hears it.
    pub(super) async fn goes_on(&self, alice: &App, what: &str) {
        for (name, from, to) in [("Alice", alice, &self.bob), ("Bob", &self.bob, alice)] {
            let what = format!("{name}: {what}");
            in_time(&self.world, async || {
                let content = json!({ "msgtype": "m.text", "body": what });
                let (chat, content) = (self.chat.clone(), content.as_object().unwrap().clone());
                let sends = |modules: Modules| async move { modules.chats.send(&chat, content, None).await };
                from.online.with(sends).await.is_ok()
            })
            .await;
            from.writes(&self.world, &self.room, &what).await;
            in_time(&self.world, async || {
                self.said(to).await.iter().all(|said| said.contains(&what))
            })
            .await;
        }
    }

    /// What `app` has of it: of the chat, and of the channel. What no longer
    /// has a text is left out.
    pub(super) async fn said(&self, app: &App) -> [Vec<String>; 2] {
        let archive = app.account.state().archive.unwrap();
        let said = async |conversation: ConversationId| {
            let all = Window::Latest { limit: 100 };
            let messages = archive.messages(&conversation, all).await.unwrap_or_default();
            let bodies = messages.iter().filter_map(|message| message.content["body"].as_str());
            bodies.map(str::to_owned).collect()
        };
        [
            said(self.chat.clone()).await,
            said(ConversationId::of_channel(&self.room)).await,
        ]
    }

    /// The phones say goodbye to each other, which takes a moment.
    pub(super) async fn closes(&self, app: App) -> Phone {
        takes(&self.world, TENTH, app.close()).await.0
    }

    /// `alice`, whose archive has lost the first page: the app cannot open it.
    async fn cannot_be_opened(&self, alice: App) -> App {
        let phone = self.closes(alice).await;
        phone.lose_page(1);
        let alice = App::open(&self.world, phone).await;
        assert_eq!(stands(&alice.account), DAMAGED);
        alice
    }
}

/// A repair that waits each time that it says how far it is.
struct Steps {
    told: tokio::sync::mpsc::UnboundedReceiver<(u64, u64)>,
    /// It does not wait any more when nobody has this.
    _goes_on: mpsc::Sender<()>,
}

/// It, and what to give to the repair.
fn step_by_step() -> (Steps, impl Fn(u64, u64) -> Result<()> + Send + 'static) {
    let (tell, told) = tokio::sync::mpsc::unbounded_channel();
    let (goes_on, may_go_on) = mpsc::channel();
    let progress = move |done, all| {
        let _ = tell.send((done, all));
        let _ = may_go_on.recv();
        Ok(())
    };
    (
        Steps {
            told,
            _goes_on: goes_on,
        },
        progress,
    )
}

/// Whatever stood on the page that is lost, the two go on talking.
#[tokio::test]
async fn a_talk_goes_on_after_a_repair() {
    for gone in [Gone::Nothing, Gone::Messages, Gone::Settings, Gone::Login] {
        let (talk, alice) = Talk::begins().await;
        let world = &talk.world;
        let before = talk.said(&alice).await;
        let phone = talk.closes(alice).await;
        phone.loses(world, gone).await;
        let mut alice = App::open(world, phone).await;
        let repaired = takes(world, TENTH, alice.online.repair_archive(|_, _| Ok(()))).await.0;
        repaired.unwrap();
        assert_eq!(Gone::of(&alice.account), gone);
        if gone == Gone::Login {
            world.log_in(&alice.account, ALICE).await.unwrap();
        }
        alice.shows(Connection::Connected).await;
        // Here all messages are on one page.
        let new = ["Alice: three", "Bob: three"].map(str::to_owned);
        let mut has = before.map(|said| if gone == Gone::Messages { Vec::new() } else { said });
        has.iter_mut().for_each(|said| said.extend(new.clone()));
        talk.goes_on(&alice, "three").await;
        for _ in 0..2 {
            assert_eq!(talk.said(&alice).await, has, "{gone:?}");
            alice = App::open(world, talk.closes(alice).await).await;
            alice.shows(Connection::Connected).await;
        }
        talk.goes_on(&alice, "four").await;
    }
}

/// iOS ends an app that it suspends in the middle of a write. The repair stops
/// before that, and everything is as it was.
#[tokio::test]
async fn a_repair_ends_before_the_system_suspends_the_app() {
    for can_be_opened in [false, true] {
        let (talk, alice) = Talk::begins().await;
        let world = &talk.world;
        let alice = if can_be_opened {
            alice
        } else {
            talk.cannot_be_opened(alice).await
        };
        let before = stands(&alice.account);
        let (mut steps, progress) = step_by_step();
        let mut repairing = pin!(takes(world, TENTH, alice.online.repair_archive(progress)));
        tokio::select! {
            step = steps.told.recv() => assert_eq!(step.unwrap().0, 0),
            ended = &mut repairing => panic!("{ended:?}"),
        }
        assert_eq!(stands(&alice.account), DAMAGED);

        alice.host.set_lifecycle(LifecycleState::Background);
        let mut suspended = pin!(takes(world, SECOND, alice.online.rest_in_background()));
        let waits = async {
            eventually(|| alice.host.current() == LifecycleState::Suspending).await;
            SystemClock.sleep(Duration::from_millis(100)).await;
        };
        tokio::select! {
            _ = &mut suspended => panic!("it is suspended in the middle of a write"),
            _ = &mut repairing => panic!("it does not wait"),
            () = waits => {}
        }
        drop(steps);
        let (((), _), (stopped, _)) = tokio::join!(suspended, repairing);
        assert_eq!(stopped.unwrap_err().code, codes::TIMEOUT);
        assert_eq!(stands(&alice.account), before);

        alice.host.set_lifecycle(LifecycleState::Foreground);
        let repaired = takes(world, TENTH, alice.online.repair_archive(|_, _| Ok(()))).await.0;
        repaired.unwrap();
        alice.shows(Connection::Connected).await;
        talk.goes_on(&alice, "three").await;
    }
}

#[tokio::test]
async fn a_repair_ends_when_the_app_closes() {
    let (talk, alice) = Talk::begins().await;
    let alice = talk.cannot_be_opened(alice).await;
    let (mut steps, progress) = step_by_step();
    let (closes, repaired) = {
        let mut repairing = Box::pin(alice.online.repair_archive(progress));
        tokio::select! {
            step = steps.told.recv() => drop(step.unwrap()),
            ended = &mut repairing => panic!("{ended:?}"),
        }
        let mut closes = Box::pin(alice.online.close());
        tokio::select! {
            () = &mut closes => panic!("something still writes"),
            () = SystemClock.sleep(Duration::from_millis(100)) => {}
        }
        drop(steps);
        tokio::join!(closes, repairing)
    };
    assert_eq!(((), repaired.unwrap_err().code.as_str()), (closes, codes::CLOSED));
    let phone = talk.closes(alice).await;
    let alice = App::open(&talk.world, phone).await;
    assert_eq!(stands(&alice.account), DAMAGED);
    alice.online.repair_archive(|_, _| Ok(())).await.unwrap();
    talk.goes_on(&alice, "three").await;
}

/// Whoever else has everything rest comes first, and nothing is at work in
/// between. The page that shows it may be gone by then.
#[tokio::test]
async fn a_repair_has_its_turn_and_goes_on_by_itself() {
    let (talk, alice) = Talk::begins().await;
    let world = &talk.world;
    let (rests, _) = takes(world, TENTH, alice.online.resting.rest()).await;
    let rests = rests.unwrap();
    let mut modules = alice.next_modules();
    let (mut steps, progress) = step_by_step();
    let mut repairing = Box::pin(takes(world, TENTH, alice.online.repair_archive(progress)));
    let waits = SystemClock.sleep(Duration::from_millis(100));
    tokio::select! {
        ended = &mut repairing => panic!("{ended:?}"),
        () = waits => assert_eq!(stands(&alice.account), (Phase::SignedIn, None)),
    }
    drop(rests);
    tokio::select! {
        step = steps.told.recv() => drop(step.unwrap()),
        ended = &mut repairing => panic!("{ended:?}"),
        _ = modules.next() => panic!("something is at work"),
    }
    drop(repairing);
    let mut next = Box::pin(takes(world, TENTH, alice.online.resting.rest()));
    tokio::select! {
        _ = &mut next => panic!("it is not over"),
        () = SystemClock.sleep(Duration::from_millis(100)) => assert_eq!(stands(&alice.account), DAMAGED),
    }
    drop(steps);
    drop(next.await.0.unwrap());
    assert_eq!(stands(&alice.account), (Phase::SignedIn, None));
    talk.goes_on(&alice, "three").await;
}
