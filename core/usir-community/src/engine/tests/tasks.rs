// SPDX-License-Identifier: AGPL-3.0-only

//! The app's core runs the engine in tasks of its own, on whatever thread.
//! That the future of a call cannot be sent there shows only where somebody
//! does send it, which nothing in this crate does: hence this.

use super::*;
use usir_types::ReportReason;

/// It has to compile, nobody runs it.
#[expect(dead_code, clippy::too_many_arguments)]
fn every_call_runs_in_a_task(
    engine: &'static Engine,
    community: &'static CommunityRef,
    user: &'static UserId,
    item: &'static SyncItem,
    message: &'static EventId,
    target: &'static ReportTarget,
    reporter: &'static dyn Reporter,
    (change, new): (Change, NewCommunity),
) {
    fn task(_: impl Future + Send + 'static) {}
    let space = &community.space_id;
    task(async move { engine.start().await });
    task(async move { engine.recall().await });
    task(async move { engine.handle(item).await });
    task(async move { engine.tick().await });
    task(async move { engine.adopt(community.clone()).await });
    task(async move { engine.join(community.clone()).await });
    task(async move { engine.apply(community.clone(), None).await });
    task(async move { engine.leave(space).await });
    task(async move { engine.forget_community(space).await?.with(Vec::new()).await });
    task(async move { engine.come_back(space).await });
    task(async move { engine.approve(space, user, reporter).await });
    task(async move { engine.reject(space, user, None).await });
    task(async move { engine.invite(space, user, reporter).await });
    task(async move { engine.complete_invites(space, &[], reporter).await });
    task(async move { engine.confirm_identity(user).await });
    task(async move { engine.change(space, change).await });
    task(async move { engine.remove(space, user, None).await });
    task(async move { engine.ban(space, user, None).await });
    task(async move { engine.unban(space, user).await });
    task(async move { engine.pinned(space).await });
    task(async move { engine.announcement(space, message).await });
    task(async move { engine.pin(space, message, false).await });
    task(async move { engine.unpin(space, message).await });
    task(async move { engine.set_nickname(space, None).await });
    task(async move { engine.set_avatar(space, None).await });
    task(async move { engine.report_recipients(space, target).await });
    task(async move { engine.report(space, target, ReportReason::Spam, None).await });
    task(async move { engine.dismiss_report(space, "").await });
    task(async move { engine.set_report_done(space, "", true).await });
    task(async move { engine.create(new).await });
    task(async move { engine.file_usage(space).await });
    task(async move { engine.check_server(space).await });
    task(async move { engine.keep_people(space, &BTreeSet::new()).await });
}
