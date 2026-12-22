// SPDX-License-Identifier: AGPL-3.0-only

//! The batches of Matrix calls behind joining and approving: one channel
//! after another, with the waits of [`crate::retry`].
//!
//! Each flow takes the single Matrix call as a closure, which the engine
//! wires to the `MatrixGateway` and tests drive without a server. A batch
//! of invitations can take minutes: its [`Batch`] tells a [`Reporter`] how
//! far it has come, and stops when that asks.

use std::future::Future;
use std::time::Duration;

use async_trait::async_trait;
use futures::future::select;
use usir_types::error::codes;
use usir_types::matrix::codes::RESTRICTED_JOIN_DENIED;
use usir_types::{Clock, ErrorKind, Result, UsirError};

use crate::invites::{ListedChannel, PlannedInvite};
use crate::retry::{RetryPolicy, RetryStats, wait_after, with_retries};

/// How joining one channel went.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Joined {
    /// The channel.
    pub channel: ListedChannel,
    /// The waits it took, or why it failed.
    pub outcome: Result<RetryStats>,
}

/// The member's app joins `channels` one after another by the restricted
/// rule: every channel of an unencrypted community after joining its space,
/// or the chat channels of the 24-hour fallback. A channel that fails does
/// not stop the others. But once one refused the member all through the
/// waits of the policy, the others are asked once each: the community's
/// server has not heard of the member yet, and a wait at every one of them
/// would take minutes for nothing.
pub async fn join_channels<F, Fut>(clock: &dyn Clock, channels: &[ListedChannel], mut join: F) -> Vec<Joined>
where
    F: FnMut(&ListedChannel) -> Fut,
    Fut: Future<Output = Result<()>>,
{
    let mut policy = RetryPolicy::RESTRICTED_JOIN;
    let mut out = Vec::with_capacity(channels.len());
    for channel in channels {
        let outcome = with_retries(clock, &policy, || join(channel))
            .await
            .map(|((), stats)| stats);
        if refused(&outcome) {
            policy.forbidden_retries = 0;
        }
        out.push(Joined {
            channel: channel.clone(),
            outcome,
        });
    }
    out
}

/// Whether the restricted rule refused the member: the community's server
/// does not know that they are in the space.
pub(crate) fn refused<T>(outcome: &Result<T>) -> bool {
    matches!(outcome, Err(e) if e.code == RESTRICTED_JOIN_DENIED)
}

/// How far a batch of invitations has come.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Progress {
    /// What the batch is doing.
    pub step: Step,
    /// Invitations dealt with: sent, or not needed (any more).
    pub done: usize,
    /// Every invitation of the batch, the one into the community included.
    pub total: usize,
}

/// What a batch of invitations is doing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    /// Inviting into the community itself.
    Space,
    /// Inviting into the channels, which hands over their earlier messages.
    Channels,
    /// Waiting this long, as the server asked, before the next try.
    RateLimited(Duration),
}

/// The other side of a batch of invitations: hears how far it has come and
/// can have it stop. C1's task object is one; `()` hears nothing and never
/// stops.
#[async_trait]
pub trait Reporter: Send + Sync {
    /// The batch has come this far.
    fn progress(&self, progress: Progress);

    /// Whether the batch is to stop.
    fn is_cancelled(&self) -> bool;

    /// Completes once the batch is to stop.
    async fn cancelled(&self);
}

#[async_trait]
impl Reporter for () {
    fn progress(&self, _: Progress) {}

    fn is_cancelled(&self) -> bool {
        false
    }

    async fn cancelled(&self) {
        std::future::pending().await
    }
}

/// What a batch that its [`Reporter`] stopped ends with.
pub(crate) fn cancelled() -> UsirError {
    UsirError::new(ErrorKind::Cancelled, codes::CANCELLED, "the invitations were cancelled")
}

/// A batch of invitations under way, for one member or several.
///
/// A cancel ends a wait at once, but lets an invitation that is on its way
/// finish: what went out is then known, and nothing more goes out.
pub struct Batch<'a> {
    clock: &'a dyn Clock,
    reporter: &'a dyn Reporter,
    done: usize,
    total: usize,
    told: Option<Progress>,
}

impl<'a> Batch<'a> {
    /// A batch of `total` invitations.
    pub fn new(clock: &'a dyn Clock, reporter: &'a dyn Reporter, total: usize) -> Self {
        Self {
            clock,
            reporter,
            done: 0,
            total,
            told: None,
        }
    }

    fn tell(&mut self, step: Step) {
        let progress = Progress {
            step,
            done: self.done,
            total: self.total,
        };
        if self.told != Some(progress) {
            self.told = Some(progress);
            self.reporter.progress(progress);
        }
    }

    /// `n` more invitations are dealt with: sent, or not needed (any more).
    pub fn advance(&mut self, step: Step, n: usize) {
        self.done += n;
        self.tell(step);
    }

    /// Sends one invitation, waiting out rate limits. Fails with the first
    /// error that waiting does not cure, or with `ErrorKind::Cancelled` once
    /// the batch is to stop.
    pub async fn send<F, Fut>(&mut self, step: Step, mut invite: F) -> Result<RetryStats>
    where
        F: FnMut() -> Fut,
        Fut: Future<Output = Result<()>>,
    {
        let mut stats = RetryStats::default();
        loop {
            if self.reporter.is_cancelled() {
                return Err(cancelled());
            }
            self.tell(step);
            let error = match invite().await {
                Ok(()) => {
                    self.advance(step, 1);
                    return Ok(stats);
                }
                Err(error) => error,
            };
            let Some(wait) = wait_after(&RetryPolicy::INVITATIONS, &mut stats, &error) else {
                return Err(error);
            };
            self.tell(Step::RateLimited(wait));
            select(self.clock.sleep(wait), self.reporter.cancelled()).await;
        }
    }
}

/// How the channel invitations of one member ended.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Sent {
    /// Keys of the channels invited, in order.
    pub invited: Vec<String>,
    /// The channel the batch stopped at and why, if it did not finish. The
    /// rest stay on the reconciler's waiting list, for this app to continue
    /// later or for another admin's app.
    pub stopped: Option<(String, UsirError)>,
    /// Waits for rate limits over the batch.
    pub waits: RetryStats,
}

/// The approver's app sends one member's planned channel invitations in
/// order, as part of `batch`. It stops at the first error that waiting does
/// not cure, for example when the server refuses the key bundle because the
/// account's daily budget of system files is spent (413): every later
/// invitation would fail the same way.
pub async fn send_invites<F, Fut>(batch: &mut Batch<'_>, plan: &[PlannedInvite], mut invite: F) -> Sent
where
    F: FnMut(&PlannedInvite) -> Fut,
    Fut: Future<Output = Result<()>>,
{
    let mut sent = Sent::default();
    for planned in plan {
        let key = planned.channel.key.clone();
        match batch.send(Step::Channels, || invite(planned)).await {
            Ok(stats) => {
                sent.waits.rate_limited += stats.rate_limited;
                sent.waits.waited += stats.waited;
                sent.invited.push(key);
            }
            Err(e) => {
                sent.stopped = Some((key, e));
                break;
            }
        }
    }
    sent
}

#[cfg(test)]
pub(crate) mod tests {
    use std::cell::RefCell;
    use std::collections::BTreeMap;
    use std::sync::Mutex;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::task::Poll;

    use futures::FutureExt;
    use usir_testkit::clock::ManualClock;
    use usir_types::RoomId;
    use usir_types::matrix::codes::{KEY_RULE_MISSING, PEER_KEY_CHANGED};

    use super::*;
    use crate::events::ChannelKind;

    /// A reporter that keeps what it heard, and cancels when a test says so
    /// or on hearing `cancel_on`.
    #[derive(Default)]
    pub(crate) struct Recorder {
        seen: Mutex<Vec<Progress>>,
        cancel_on: Option<Progress>,
        cancelled: AtomicBool,
    }

    impl Recorder {
        /// Cancels once the batch is at `step` with `done` of `total`.
        pub(crate) fn cancelling_on(step: Step, done: usize, total: usize) -> Self {
            Self {
                cancel_on: Some(Progress { step, done, total }),
                ..Self::default()
            }
        }

        pub(crate) fn cancel(&self) {
            self.cancelled.store(true, Ordering::SeqCst);
        }

        /// What it heard, as (step, done, total).
        pub(crate) fn seen(&self) -> Vec<(Step, usize, usize)> {
            let seen = self.seen.lock().unwrap();
            seen.iter().map(|p| (p.step, p.done, p.total)).collect()
        }
    }

    #[async_trait]
    impl Reporter for Recorder {
        fn progress(&self, progress: Progress) {
            self.seen.lock().unwrap().push(progress);
            if self.cancel_on == Some(progress) {
                self.cancel();
            }
        }

        fn is_cancelled(&self) -> bool {
            self.cancelled.load(Ordering::SeqCst)
        }

        /// Wakes nobody: the tests poll again after they cancel.
        async fn cancelled(&self) {
            std::future::poll_fn(|_| {
                if self.is_cancelled() {
                    Poll::Ready(())
                } else {
                    Poll::Pending
                }
            })
            .await
        }
    }

    fn channel(key: &str, kind: ChannelKind) -> ListedChannel {
        ListedChannel {
            key: key.into(),
            kind,
            order: 0,
            room: RoomId::new(format!("!{key}")),
        }
    }

    fn planned(key: &str, kind: ChannelKind) -> PlannedInvite {
        PlannedInvite {
            channel: channel(key, kind),
            share_history: true,
        }
    }

    fn three() -> [PlannedInvite; 3] {
        [
            planned("announcements", ChannelKind::Announcement),
            planned("files", ChannelKind::Files),
            planned("general", ChannelKind::Chat),
        ]
    }

    fn limited(ms: u64) -> UsirError {
        UsirError::new(ErrorKind::RateLimited, codes::M_LIMIT_EXCEEDED, "429").with_retry_after_ms(ms)
    }

    async fn drive<T>(clock: &ManualClock, future: impl Future<Output = T>) -> T {
        let mut future = Box::pin(future);
        loop {
            if let Some(out) = (&mut future).now_or_never() {
                return out;
            }
            assert!(clock.advance_to_next().is_some(), "stuck without a sleep");
        }
    }

    #[tokio::test]
    async fn joins_wait_for_the_space_join_to_arrive() {
        let clock = ManualClock::default();
        let channels = [channel("general", ChannelKind::Chat), channel("c00", ChannelKind::Chat)];
        // The community's server refuses general twice, then lets it in;
        // c00 does not exist any more.
        let refusals = RefCell::new(BTreeMap::from([("general".to_owned(), 2u32)]));
        let joins = drive(
            &clock,
            join_channels(&clock, &channels, |c| {
                let key = c.key.clone();
                let left = {
                    let mut r = refusals.borrow_mut();
                    let left = r.get(&key).copied().unwrap_or(0);
                    if left > 0 {
                        r.insert(key.clone(), left - 1);
                    }
                    left
                };
                async move {
                    if key == "c00" {
                        Err(UsirError::not_found("gone"))
                    } else if left > 0 {
                        Err(UsirError::new(ErrorKind::Forbidden, RESTRICTED_JOIN_DENIED, "not yet"))
                    } else {
                        Ok(())
                    }
                }
            }),
        )
        .await;
        assert_eq!(joins[0].outcome.as_ref().map(|s| s.forbidden), Ok(2));
        assert_eq!(joins[1].outcome.as_ref().map_err(|e| e.kind), Err(ErrorKind::NotFound));
    }

    #[tokio::test]
    async fn a_member_nobody_has_heard_of_waits_at_one_channel_only() {
        let clock = ManualClock::default();
        let start = clock.now();
        let asked = RefCell::new(BTreeMap::<String, u32>::new());
        let channels: Vec<_> = ["c00", "c01", "c02"].map(|k| channel(k, ChannelKind::Chat)).into();
        let joins = drive(
            &clock,
            join_channels(&clock, &channels, |c| {
                *asked.borrow_mut().entry(c.key.clone()).or_default() += 1;
                async { Err(UsirError::new(ErrorKind::Forbidden, RESTRICTED_JOIN_DENIED, "not yet")) }
            }),
        )
        .await;
        assert!(joins.iter().all(|j| refused(&j.outcome)));
        let asked: Vec<u32> = asked.into_inner().into_values().collect();
        assert_eq!(asked, [21, 1, 1]);
        assert_eq!(clock.now(), start.saturating_add(Duration::from_secs(10)));
    }

    /// A failure of any other kind says nothing about the next channel.
    #[tokio::test]
    async fn a_channel_without_an_answer_leaves_the_others_their_waits() {
        let clock = ManualClock::default();
        let asked = RefCell::new(BTreeMap::<String, u32>::new());
        let channels: Vec<_> = ["c00", "c01"].map(|k| channel(k, ChannelKind::Chat)).into();
        let joins = drive(
            &clock,
            join_channels(&clock, &channels, |c| {
                let mut asked = asked.borrow_mut();
                let times = asked.entry(c.key.clone()).or_default();
                *times += 1;
                let answer = match (c.key.as_str(), *times) {
                    ("c00", _) => Err(UsirError::network("connection reset")),
                    (_, 1..=3) => Err(UsirError::new(ErrorKind::Forbidden, RESTRICTED_JOIN_DENIED, "not yet")),
                    _ => Ok(()),
                };
                async { answer }
            }),
        )
        .await;
        assert_eq!(joins[0].outcome.as_ref().map_err(|e| e.kind), Err(ErrorKind::Network));
        assert_eq!(joins[1].outcome.as_ref().map(|s| s.forbidden), Ok(3));
    }

    #[tokio::test]
    async fn invitations_go_out_in_order_and_report_progress() {
        let clock = ManualClock::default();
        let reporter = Recorder::default();
        let calls = RefCell::new(Vec::new());
        let sent = drive(&clock, async {
            let mut batch = Batch::new(&clock, &reporter, 4);
            batch.send(Step::Space, || async { Ok(()) }).await.unwrap();
            send_invites(&mut batch, &three(), |p| {
                calls.borrow_mut().push(p.channel.key.clone());
                let first_files =
                    p.channel.key == "files" && calls.borrow().iter().filter(|k| *k == "files").count() == 1;
                async move { if first_files { Err(limited(700)) } else { Ok(()) } }
            })
            .await
        })
        .await;
        assert_eq!(sent.invited, ["announcements", "files", "general"]);
        assert_eq!(sent.stopped, None);
        assert_eq!(sent.waits.rate_limited, 1);
        assert_eq!(*calls.borrow(), ["announcements", "files", "files", "general"]);
        assert_eq!(
            reporter.seen(),
            [
                (Step::Space, 0, 4),
                (Step::Space, 1, 4),
                (Step::Channels, 1, 4),
                (Step::Channels, 2, 4),
                (Step::RateLimited(Duration::from_millis(700)), 2, 4),
                (Step::Channels, 2, 4),
                (Step::Channels, 3, 4),
                (Step::Channels, 4, 4),
            ]
        );
    }

    #[tokio::test]
    async fn a_refused_key_bundle_stops_the_batch() {
        let clock = ManualClock::default();
        let reporter = Recorder::default();
        let sent = drive(&clock, async {
            let mut batch = Batch::new(&clock, &reporter, 3);
            send_invites(&mut batch, &three(), |p| {
                let key = p.channel.key.clone();
                async move {
                    match key.as_str() {
                        "files" => Err(UsirError::new(ErrorKind::InvalidInput, "M_TOO_LARGE", "HTTP 413")),
                        _ => Ok(()),
                    }
                }
            })
            .await
        })
        .await;
        assert_eq!(sent.invited, ["announcements"]);
        let (key, error) = sent.stopped.expect("stopped");
        assert_eq!(key, "files");
        assert_eq!(error.code, "M_TOO_LARGE");
        assert_eq!(reporter.seen(), [(Step::Channels, 0, 3), (Step::Channels, 1, 3)]);
    }

    /// Without a key rule, or with another master key than the one checked,
    /// the gateway hands over nothing and invites nobody: neither counts as
    /// an invitation somebody else sent.
    #[tokio::test]
    async fn an_invitation_that_did_not_go_out_does_not_count() {
        for code in [KEY_RULE_MISSING, PEER_KEY_CHANGED] {
            let clock = ManualClock::default();
            let mut batch = Batch::new(&clock, &(), 3);
            let refused = |_: &PlannedInvite| async { Err(UsirError::new(ErrorKind::Conflict, code, "refused")) };
            let sent = send_invites(&mut batch, &three(), refused).await;
            assert!(sent.invited.is_empty(), "{code}");
            let (key, error) = sent.stopped.expect("stopped");
            assert_eq!((key.as_str(), error.code.as_str()), ("announcements", code));
        }
    }

    #[tokio::test]
    async fn a_cancel_lets_the_invitation_on_its_way_finish() {
        let clock = ManualClock::default();
        let reporter = Recorder::default();
        let calls = RefCell::new(Vec::new());
        let sent = drive(&clock, async {
            let mut batch = Batch::new(&clock, &reporter, 3);
            send_invites(&mut batch, &three(), |p| {
                calls.borrow_mut().push(p.channel.key.clone());
                // The app cancels while the server handles the first one.
                reporter.cancel();
                async { Ok(()) }
            })
            .await
        })
        .await;
        assert_eq!(*calls.borrow(), ["announcements"]);
        assert_eq!(sent.invited, ["announcements"]);
        let (key, error) = sent.stopped.expect("stopped");
        assert_eq!((key.as_str(), error.kind), ("files", ErrorKind::Cancelled));
        assert_eq!(error.code, codes::CANCELLED);
        assert_eq!(reporter.seen(), [(Step::Channels, 0, 3), (Step::Channels, 1, 3)]);
    }

    #[tokio::test]
    async fn a_cancel_ends_the_wait_for_a_rate_limit() {
        let clock = ManualClock::default();
        let start = clock.now();
        let minute = Duration::from_secs(60);
        let reporter = Recorder::cancelling_on(Step::RateLimited(minute), 0, 3);
        let calls = RefCell::new(0);
        let mut batch = Batch::new(&clock, &reporter, 3);
        let plan = three();
        // Not driven: the batch ends without the clock moving.
        let sent = send_invites(&mut batch, &plan, |_| {
            *calls.borrow_mut() += 1;
            async { Err(limited(60_000)) }
        })
        .now_or_never()
        .expect("the wait ended");
        assert_eq!(*calls.borrow(), 1);
        assert!(sent.invited.is_empty());
        assert_eq!(sent.stopped.expect("stopped").1.kind, ErrorKind::Cancelled);
        assert_eq!(clock.now(), start);
    }

    #[tokio::test]
    async fn a_batch_cancelled_before_it_starts_sends_nothing() {
        let clock = ManualClock::default();
        let reporter = Recorder::default();
        reporter.cancel();
        let mut batch = Batch::new(&clock, &reporter, 1);
        let error = batch
            .send(Step::Space, || async { panic!("sent although cancelled") })
            .await
            .unwrap_err();
        assert_eq!(error.kind, ErrorKind::Cancelled);
        assert!(reporter.seen().is_empty());
    }
}
