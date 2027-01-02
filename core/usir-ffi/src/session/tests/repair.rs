// SPDX-License-Identifier: AGPL-3.0-only

//! A damaged archive, from what the app shows of it to what it shows once
//! what can still be read is saved.

use std::ops::Range;
use std::os::unix::fs::FileExt as _;

use serde_json::json;
use usir_types::archive::{ConversationKind, Mutation, Window, codes as archive_codes};
use usir_types::error::codes::NO_SESSION;
use usir_types::{Archive as _, ConversationId, RoomId};

use super::*;
use crate::api::auth::{ArchiveLosses, ArchiveState};
use crate::backup::tests::{conversation, message};

/// The size of a page of an archive.
const PAGE: usize = 4096;

const WHOLE: ArchiveState = ArchiveState {
    damaged: false,
    lost: None,
};
const DAMAGED: ArchiveState = ArchiveState {
    damaged: true,
    lost: None,
};

/// What the app shows of the archive of `phone`.
fn shown_by(phone: &Phone) -> Screen<ArchiveState> {
    let (shown, screen) = watch::channel(None);
    let listener = move |now| {
        shown.send_replace(Some(now));
        true
    };
    tokio::spawn(follow(phone.core.account.states(), archive_state, listener));
    Screen::on(screen)
}

/// The storage of `phone` loses some pages of the archive while the app is
/// closed: those that `which` chooses, when there are so many.
async fn loses_pages(world: &World, phone: Phone, which: impl FnOnce(u64) -> Range<u64>) -> Phone {
    world.meanwhile(Duration::from_millis(100), phone.core.close()).await;
    let Phone { dir, secrets, .. } = phone;
    let place = fs::read_dir(dir.path().join("archive")).unwrap().next().unwrap();
    let file = place.unwrap().path().join("archive.db");
    let file = fs::File::options().write(true).open(file).unwrap();
    let pages = file.metadata().unwrap().len() / PAGE as u64;
    for page in which(pages) {
        file.write_all_at(&[7; PAGE], page * PAGE as u64).unwrap();
    }
    world.open(dir, secrets).await
}

#[tokio::test]
async fn an_archive_that_cannot_be_opened_is_repaired() {
    let world = World::new();
    let phone = world.phone().await;
    let nobody = phone.auth.repair_archive().await.unwrap();
    assert_eq!(nobody.wait().await.unwrap_err().code, NO_SESSION);
    phone.auth.mark_losses_seen().await.unwrap();
    let (_, user) = phone.log_in(&world, "alice@mail.test").await;
    shown_by(&phone).shows(|now| *now == WHOLE).await;

    let phone = loses_pages(&world, phone, |_| 0..1).await;
    let damaged = Some(SessionReason::ArchiveDamaged);
    let damaged = state(SessionPhase::ArchiveUnavailable, user.as_deref(), damaged);
    phone.hears(damaged.clone()).await;
    let mut shown = shown_by(&phone);
    shown.shows(|now| *now == DAMAGED).await;

    let stopped = phone.auth.repair_archive().await.unwrap();
    stopped.cancel().await.unwrap();
    assert_eq!(stopped.wait().await.unwrap_err().kind, ErrorKind::Cancelled);
    phone.hears(damaged).await;

    let repair = phone.auth.repair_archive().await.unwrap();
    repair.wait().await.unwrap();
    let TaskProgress { done, total, stage } = repair.latest().unwrap();
    assert_eq!((Some(done), stage.as_str()), (total, "pages"));
    phone.hears(state(SessionPhase::SignedIn, user.as_deref(), None)).await;
    shown.shows(|now| *now == WHOLE).await;
}

#[tokio::test]
async fn the_app_says_what_was_lost_until_the_user_has_seen_it() {
    let world = World::new();
    let phone = world.phone().await;
    let (_, user) = phone.log_in(&world, "alice@mail.test").await;
    let signed_in = state(SessionPhase::SignedIn, user.as_deref(), None);
    let club = ConversationId::of_channel(&RoomId::new("!club"));
    // Then these are on most of its pages.
    let mut long = vec![conversation(&club, ConversationKind::Channel, json!({}))];
    long.extend((0..400).map(|at| message(&club, at)).map(|message| match message {
        Mutation::PutMessage(mut message) => {
            message.content = json!({ "msgtype": "m.text", "body": "x".repeat(500) });
            Mutation::PutMessage(message)
        }
        other => other,
    }));
    let archive = async |phone: &Phone| phone.core.online.present().await.unwrap().archive().unwrap().clone();
    archive(&phone).await.commit(long).await.unwrap();

    let phone = loses_pages(&world, phone, |pages| pages / 2..pages / 2 + 3).await;
    phone.hears(signed_in.clone()).await;
    let mut shown = shown_by(&phone);
    shown.shows(|now| *now == WHOLE).await;
    let all = || Window::Latest { limit: 1000 };
    let read = archive(&phone).await.messages(&club, all()).await;
    assert_eq!(read.unwrap_err().code, archive_codes::UNREADABLE);
    shown.shows(|now| *now == DAMAGED).await;
    phone.hears(signed_in.clone()).await;

    let heard = phone.heard.lock().unwrap().len();
    let repair = phone.auth.repair_archive().await.unwrap();
    let repaired = world.meanwhile(Duration::from_millis(100), repair.wait()).await;
    repaired.unwrap();
    let now = shown.shows(|now| !now.damaged && now.lost.is_some()).await;
    let Some(ArchiveLosses { messages, settings }) = now.lost else {
        unreachable!("something is lost");
    };
    let left = archive(&phone).await.messages(&club, all()).await.unwrap();
    assert_eq!((messages as usize + left.len(), settings), (400, false));
    assert!(messages > 0);
    // The pages go on as they were.
    assert_eq!(phone.heard.lock().unwrap().len(), heard);
    phone.auth.mark_losses_seen().await.unwrap();
    shown.shows(|now| *now == WHOLE).await;
}
