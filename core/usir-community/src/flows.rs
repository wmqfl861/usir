// SPDX-License-Identifier: AGPL-3.0-only

//! The batches of Matrix calls behind joining and approving: one channel
//! after another, with the waits of [`crate::retry`].
//!
//! Each flow takes the single Matrix call as a closure, so that `usir-core`
//! wires it to the `MatrixGateway` (and to WP3's invitation with or without
//! the history keys once it exists) and tests drive it without a server.

use std::future::Future;
use std::time::Duration;

use usir_types::{Clock, ErrorKind, Result, UsirError};

use crate::invites::{ListedChannel, PlannedInvite};
use crate::retry::{RetryPolicy, RetryStats, with_retries};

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
/// not stop the others.
pub async fn join_channels<F, Fut>(clock: &dyn Clock, channels: &[ListedChannel], mut join: F) -> Vec<Joined>
where
    F: FnMut(&ListedChannel) -> Fut,
    Fut: Future<Output = Result<()>>,
{
    let mut out = Vec::with_capacity(channels.len());
    for channel in channels {
        let outcome = with_retries(clock, &RetryPolicy::RESTRICTED_JOIN, || join(channel), |_, _| {})
            .await
            .map(|((), stats)| stats);
        out.push(Joined {
            channel: channel.clone(),
            outcome,
        });
    }
    out
}

/// Where an approval batch is, for the approver's view.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Progress {
    /// Invitations sent so far.
    pub sent: usize,
    /// Invitations in the batch.
    pub total: usize,
    /// The server asked to wait this long before the next one.
    pub waiting: Option<Duration>,
}

/// How an approval batch ended.
#[derive(Clone, Debug, PartialEq, Eq)]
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

/// The approver's app sends the planned invitations in order, waiting out
/// rate limits and telling the view how far it got. It stops at the first
/// error that waiting does not cure, for example when the server refuses the
/// key bundle because the account's daily budget of system files is spent
/// (413): every later invitation would fail the same way.
pub async fn send_invites<F, Fut>(
    clock: &dyn Clock,
    plan: &[PlannedInvite],
    mut invite: F,
    mut progress: impl FnMut(Progress),
) -> Sent
where
    F: FnMut(&PlannedInvite) -> Fut,
    Fut: Future<Output = Result<()>>,
{
    let total = plan.len();
    let mut sent = Sent {
        invited: Vec::new(),
        stopped: None,
        waits: RetryStats::default(),
    };
    progress(Progress {
        sent: 0,
        total,
        waiting: None,
    });
    for planned in plan {
        let done = sent.invited.len();
        let result = with_retries(
            clock,
            &RetryPolicy::INVITATIONS,
            || invite(planned),
            |_, wait| {
                progress(Progress {
                    sent: done,
                    total,
                    waiting: Some(wait),
                })
            },
        )
        .await;
        match result {
            Ok(((), stats)) => {
                sent.waits.rate_limited += stats.rate_limited;
                sent.waits.waited += stats.waited;
                sent.invited.push(planned.channel.key.clone());
                progress(Progress {
                    sent: sent.invited.len(),
                    total,
                    waiting: None,
                });
            }
            // Someone else invited the member meanwhile: nothing to do.
            Err(e) if e.kind == ErrorKind::Conflict => {
                sent.invited.push(planned.channel.key.clone());
                progress(Progress {
                    sent: sent.invited.len(),
                    total,
                    waiting: None,
                });
            }
            Err(e) => {
                sent.stopped = Some((planned.channel.key.clone(), e));
                break;
            }
        }
    }
    sent
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::collections::BTreeMap;

    use futures::FutureExt;
    use usir_testkit::clock::ManualClock;
    use usir_types::RoomId;
    use usir_types::error::codes;
    use usir_types::matrix::codes::RESTRICTED_JOIN_DENIED;

    use super::*;
    use crate::events::ChannelKind;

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
    async fn invitations_go_out_in_order_and_report_progress() {
        let clock = ManualClock::default();
        let plan = [
            planned("announcements", ChannelKind::Announcement),
            planned("files", ChannelKind::Files),
            planned("general", ChannelKind::Chat),
        ];
        let calls = RefCell::new(Vec::new());
        let mut seen = Vec::new();
        let sent = drive(
            &clock,
            send_invites(
                &clock,
                &plan,
                |p| {
                    calls.borrow_mut().push(p.channel.key.clone());
                    let first_files =
                        p.channel.key == "files" && calls.borrow().iter().filter(|k| *k == "files").count() == 1;
                    async move {
                        if first_files {
                            Err(UsirError::new(ErrorKind::RateLimited, codes::M_LIMIT_EXCEEDED, "429")
                                .with_retry_after_ms(700))
                        } else {
                            Ok(())
                        }
                    }
                },
                |p| seen.push(p),
            ),
        )
        .await;
        assert_eq!(sent.invited, ["announcements", "files", "general"]);
        assert_eq!(sent.stopped, None);
        assert_eq!(sent.waits.rate_limited, 1);
        assert_eq!(*calls.borrow(), ["announcements", "files", "files", "general"]);
        assert_eq!(
            seen.first(),
            Some(&Progress {
                sent: 0,
                total: 3,
                waiting: None
            })
        );
        assert!(seen.contains(&Progress {
            sent: 1,
            total: 3,
            waiting: Some(Duration::from_millis(700))
        }));
        assert_eq!(
            seen.last(),
            Some(&Progress {
                sent: 3,
                total: 3,
                waiting: None
            })
        );
    }

    #[tokio::test]
    async fn a_refused_key_bundle_stops_the_batch() {
        let clock = ManualClock::default();
        let plan = [
            planned("announcements", ChannelKind::Announcement),
            planned("files", ChannelKind::Files),
            planned("general", ChannelKind::Chat),
        ];
        let sent = drive(
            &clock,
            send_invites(
                &clock,
                &plan,
                |p| {
                    let key = p.channel.key.clone();
                    async move {
                        match key.as_str() {
                            "announcements" => {
                                Err(UsirError::new(ErrorKind::Conflict, "M_FORBIDDEN", "already invited"))
                            }
                            "files" => Err(UsirError::new(ErrorKind::InvalidInput, "M_TOO_LARGE", "HTTP 413")),
                            _ => Ok(()),
                        }
                    }
                },
                |_| {},
            ),
        )
        .await;
        assert_eq!(sent.invited, ["announcements"]);
        let (key, error) = sent.stopped.expect("stopped");
        assert_eq!(key, "files");
        assert_eq!(error.code, "M_TOO_LARGE");
    }
}
