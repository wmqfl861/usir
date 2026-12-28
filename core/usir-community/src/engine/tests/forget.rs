// SPDX-License-Identifier: AGPL-3.0-only

//! The user deletes a community that they are out of from the phone: nothing
//! of it stays there, and it is back only when they join or apply again, or
//! somebody invites them.

use usir_types::archive::{ConversationKind, ConversationRecord};
use usir_types::{ConversationId, ReportReason};

use super::*;

impl Member {
    async fn forgets(&self, c: &Community) -> usir_types::Result<Vec<Update>> {
        self.forgets_with(c, Vec::new()).await
    }

    async fn forgets_with(&self, c: &Community, others: Vec<Mutation>) -> usir_types::Result<Vec<Update>> {
        self.engine.forget_community(&c.space).await?.with(others).await
    }

    /// Leaves the community, and hears of it with a sync.
    async fn leaves(&self, c: &Community) {
        self.engine.leave(&c.space).await.unwrap();
        self.settle().await;
        assert_eq!(self.state(c), Some(CommunityState::Left));
    }

    /// The records that the archive has about the community, and the others.
    async fn archive_of(&self, c: &Community) -> [Vec<(String, Vec<u8>)>; 2] {
        let records = self.archive.records(ARCHIVE_MODULE, "").await.unwrap();
        let (about, others) = records.into_iter().partition(|(key, _)| key.contains(c.space.as_str()));
        [about, others]
    }

    /// How many reports there are, sent and received.
    fn reports_in(&self, c: &Community) -> [usize; 2] {
        let (sent, received) = (
            &self.engine.sent_reports(&c.space),
            &self.engine.received_reports(&c.space),
        );
        [sent.len(), received.len()]
    }

    /// Neither the engine nor the archive has the community.
    async fn has_nothing_of(&self, c: &Community) {
        assert_eq!(self.state(c), None);
        assert_eq!(self.archive_of(c).await[0], []);
    }
}

impl Community {
    /// Its server dissolves it, and has not taken anybody out of it yet.
    async fn is_dissolved(&self) {
        let marker = json!({ "v": 1, "dissolved_ts": self.clock.now().as_millis() });
        let marker = StateEvent::new(events::DISSOLVED, marker);
        self.service.send_state(&self.space, marker).await.unwrap();
    }
}

/// Ann comes to be an admin of `c`, and her phone has a record of every kind
/// about it and about `bob`, another member.
async fn everything_of(c: &Community, ann: &Member, bob: &str) {
    let owner = c.owner_app().await;
    let bob = c.cross_signed_member(bob).await;
    for member in [ann, &bob] {
        c.lets_in(&owner, member).await;
    }
    let roles = StateEvent::new(events::ROLES, json!({ "v": 1, "admins": [ann.id] }));
    c.service.send_state(&c.space, roles).await.unwrap();
    ann.settle().await;
    bob.settle().await;
    ann.engine.set_nickname(&c.space, Some("小安")).await.unwrap();
    let people = BTreeSet::from([bob.id.clone()]);
    ann.engine.keep_people(&c.space, &people).await.unwrap();
    for (reporter, reported) in [(&bob, &owner), (ann, &bob)] {
        let target = ReportTarget::Member(reported.id.clone());
        let report = reporter.engine.report(&c.space, &target, ReportReason::Spam, None);
        report.await.unwrap();
    }
    ann.settle().await;
    ann.engine.tick().await.unwrap();
    let [about, _] = ann.archive_of(c).await;
    for kind in ["device/", "person/", "report/got/", "report/sent/", "space/"] {
        assert!(about.iter().any(|(key, _)| key.starts_with(kind)), "{kind}");
    }
}

#[tokio::test]
async fn nothing_of_a_deleted_community_stays() {
    for is_dissolved in [false, true] {
        let c = Community::new("approval").await;
        let ann = c.cross_signed_member("ann").await;
        everything_of(&c, &ann, "bob").await;
        let other = Community::on(c.server.clone(), c.clock.clone(), "approval").await;
        everything_of(&other, &ann, "carol").await;
        match is_dissolved {
            false => ann.leaves(&c).await,
            // She is still in it, and an admin.
            true => {
                c.is_dissolved().await;
                ann.settle().await;
            }
        }
        let [_, others] = ann.archive_of(&c).await;
        let the_other = ann.view(&other);
        assert_eq!(ann.reports_in(&other), [1, 1]);
        assert_eq!(ann.reports_in(&c), [1, usize::from(is_dissolved)]);

        assert_eq!(ann.forgets(&c).await.unwrap(), [Update::Changed(c.space.clone())]);
        ann.has_nothing_of(&c).await;
        assert_eq!(ann.archive_of(&c).await[1], others);
        assert_eq!(ann.view(&other), the_other);
        assert_eq!((ann.reports_in(&c), ann.reports_in(&other)), ([0, 0], [1, 1]));

        ann.settle().await;
        ann.engine.tick().await.unwrap();
        ann.has_nothing_of(&c).await;
        let ann = ann.restart(&c).await;
        ann.engine.begin().await.unwrap();
        ann.settle().await;
        ann.has_nothing_of(&c).await;
        assert_eq!(ann.reports_in(&other), [1, 1]);
    }
}

/// What the account is in or waits for has to end first.
#[tokio::test]
async fn only_what_the_account_is_out_of_can_be_deleted() {
    let refused = async |member: &Member, c: &Community, state: CommunityState| {
        let before = member.archive_of(c).await;
        let error = member.forgets(c).await.unwrap_err();
        assert_eq!(error.kind, ErrorKind::Forbidden, "{state:?}");
        assert_eq!(member.state(c), Some(state));
        assert_eq!(member.archive_of(c).await, before, "{state:?}");
    };
    let goes = async |member: &Member, c: &Community, end: &str| {
        assert!(member.view(c).state.is_out(), "{end}");
        member.forgets(c).await.unwrap();
        member.has_nothing_of(c).await;
        let error = member.forgets(c).await.unwrap_err();
        assert_eq!(error.kind, ErrorKind::NotFound, "{end}");
    };
    for end in ["left", "removed", "banned", "undone", "blocked", "dissolved"] {
        let c = Community::new("approval").await;
        let ann = c.insider("ann").await;
        refused(&ann, &c, CommunityState::Member).await;
        match end {
            "left" => drop(ann.engine.leave(&c.space).await.unwrap()),
            "removed" => c.owner.kick(&c.space, &ann.id, None).await.unwrap(),
            "banned" => c.owner.ban(&c.space, &ann.id, None).await.unwrap(),
            "undone" | "blocked" => {
                c.service.kick(&c.space, &ann.id, None).await.unwrap();
                ann.settle().await;
                let mut why = undone(&c, &ann.id, &user("usir-service"), "members", 5000);
                if let (SyncItem::Timeline(event), "blocked") = (&mut why, end) {
                    let error = json!({ "errcode": "USIR_GOVERNANCE_SERVER_BLOCKED" });
                    event.content[events::CAUSE_FIELD]["error"] = error;
                }
                ann.engine.handle(&why).await.unwrap();
                let state = ann.view(&c).state;
                let is_blocked = matches!(state, CommunityState::Blocked { .. });
                let is_undone = matches!(state, CommunityState::JoinUndone { .. });
                assert_eq!([is_undone, is_blocked], [end == "undone", end == "blocked"]);
            }
            _ => c.is_dissolved().await,
        }
        ann.settle().await;
        goes(&ann, &c, end).await;
    }

    let c = Community::new("approval").await;
    let [ann, bob] = [c.member("ann").await, c.member("bob").await];
    ann.engine.apply(c.here(), None).await.unwrap();
    refused(&ann, &c, CommunityState::Applied).await;
    let turned_down = membership_event(&c, &ann.id, &user("owner"), "leave");
    ann.engine.handle(&turned_down).await.unwrap();
    goes(&ann, &c, "turned down").await;

    c.owner.invite(&c.space, &bob.id).await.unwrap();
    bob.settle().await;
    refused(&bob, &c, CommunityState::Invited).await;
}

/// What others have in the archive about it goes along, and either all of it
/// goes or nothing.
#[tokio::test]
async fn all_of_it_goes_or_nothing() {
    let c = Community::new("approval").await;
    let ann = c.cross_signed_member("ann").await;
    everything_of(&c, &ann, "bob").await;
    ann.leaves(&c).await;
    let channel = |key: &str| ConversationRecord {
        id: ConversationId::of_channel(c.room(key)),
        kind: ConversationKind::Channel,
        room_id: Some(c.room(key).clone()),
        last_activity: c.clock.now(),
        data: json!({}),
    };
    let general = channel("general");
    let put = Mutation::PutConversation(general.clone());
    ann.archive.commit(vec![put]).await.unwrap();
    let messages = Mutation::DeleteConversation(general.id.clone());
    let before = (ann.view(&c), ann.archive_of(&c).await);

    // The archive has no such channel.
    let refused = Mutation::SetUnread {
        conversation: channel("talk").id,
        count: 0,
    };
    let refused = ann.forgets_with(&c, vec![messages.clone(), refused]).await;
    assert_eq!(refused.unwrap_err().kind, ErrorKind::NotFound);
    ann.archive.fail_next_commit();
    ann.forgets_with(&c, vec![messages.clone()]).await.unwrap_err();
    // Whoever asks and does not go on.
    drop(ann.engine.forget_community(&c.space).await.unwrap());
    assert_eq!((ann.view(&c), ann.archive_of(&c).await), before);
    assert_eq!(ann.engine.sent_reports(&c.space).len(), 1);
    assert_eq!(
        ann.archive.conversation(&general.id).await.unwrap(),
        Some(general.clone())
    );

    ann.forgets_with(&c, vec![messages]).await.unwrap();
    ann.has_nothing_of(&c).await;
    assert_eq!(ann.archive.conversation(&general.id).await.unwrap(), None);
}

/// Nobody changes the community or writes any of it down until it is gone.
#[tokio::test]
async fn everything_else_waits_for_the_end() {
    let c = Community::new("open").await;
    let ann = c.joined("ann").await;
    ann.leaves(&c).await;
    let invited = SyncItem::Invited {
        room_id: c.space.clone(),
        inviter: Some(user("owner")),
    };
    let going = ann.engine.forget_community(&c.space).await.unwrap();
    let mut comes = Box::pin(ann.engine.handle(&invited));
    assert!(futures::poll!(comes.as_mut()).is_pending());
    going.with(Vec::new()).await.unwrap();
    comes.await.unwrap();
    // A new one, of which the phone knows what came along.
    assert_ne!(ann.state(&c), Some(CommunityState::Left));
}

/// So does this for whoever writes a name or a report down just now.
#[tokio::test]
async fn it_waits_for_what_is_being_written() {
    let c = Community::new("open").await;
    let ann = c.joined("ann").await;
    ann.leaves(&c).await;
    let engine = &ann.engine;
    for writes in [&engine.people_writes, &engine.report_writes] {
        let writing = writes.lock().await;
        let mut going = Box::pin(ann.forgets(&c));
        assert!(futures::poll!(going.as_mut()).is_pending());
        drop((going, writing));
        assert_eq!(ann.state(&c), Some(CommunityState::Left));
    }
    ann.forgets(&c).await.unwrap();
    ann.has_nothing_of(&c).await;
}

/// The leave comes with a sync only after that, and with a server that says
/// it all again.
#[tokio::test]
async fn what_comes_late_does_not_bring_it_back() {
    let c = Community::new("open").await;
    let ann = c.joined("ann").await;
    ann.engine.leave(&c.space).await.unwrap();
    ann.forgets(&c).await.unwrap();
    let again = ann.restart(&c).await;
    again.engine.begin().await.unwrap();
    let mut items = Vec::new();
    for _ in 0..3 {
        items.extend(ann.client.sync_once(Duration::ZERO).await.unwrap());
    }
    let own = |item: &&SyncItem| matches!(item, SyncItem::Timeline(event) if event.room_id == c.space);
    assert!(items.iter().any(|item| own(&item)), "{items:?}");
    items.push(membership_event(&c, &ann.id, &ann.id, "join"));
    items.push(membership_event(&c, &ann.id, &ann.id, "leave"));
    items.push(SyncItem::Gone {
        room_id: c.space.clone(),
    });
    items.push(SyncItem::Members {
        room_id: c.space.clone(),
    });
    for phone in [&ann, &again] {
        for item in &items {
            assert_eq!(phone.engine.handle(item).await.unwrap(), [], "{item:?}");
            phone.has_nothing_of(&c).await;
        }
        phone.engine.tick().await.unwrap();
        phone.has_nothing_of(&c).await;
    }
}

/// As if they had never been in it.
#[tokio::test]
async fn coming_back_begins_anew() {
    let c = Community::new("approval").await;
    let ann = c.cross_signed_member("ann").await;
    everything_of(&c, &ann, "bob").await;
    ann.leaves(&c).await;
    ann.forgets(&c).await.unwrap();

    ann.engine.apply(c.here(), None).await.unwrap();
    assert_eq!(ann.state(&c), Some(CommunityState::Applied));
    let owner = c.owner_app().await;
    let sent = owner.engine.approve(&c.space, &ann.id, &()).await.unwrap();
    assert_eq!(sent.stopped, None);
    ann.settle().await;
    assert_eq!(ann.state(&c), Some(CommunityState::Member));
    for (key, ..) in CHANNELS {
        assert_eq!(ann.access(&c, key), full(), "{key}");
    }
    assert_eq!(ann.rules(&c), c.encrypted_rules());
    assert_eq!(ann.engine.sent_reports(&c.space), []);
    assert_eq!(ann.engine.received_reports(&c.space), []);
}

/// Also into the channels that did not let the account in for good.
#[tokio::test]
async fn channels_that_let_nobody_in_are_tried_again_after_that() {
    let c = Community::new("open").await;
    let ann = c.member("ann").await;
    let general = c.room("general");
    let rule = c.service.state(general, "m.room.join_rules", "").await.unwrap();
    let set_rule = |content: Value| {
        let rule = StateEvent::new("m.room.join_rules", content);
        c.service.send_state(general, rule)
    };
    set_rule(json!({ "join_rule": "invite" })).await.unwrap();
    ann.join_uninvited(&c).await;
    assert_eq!(ann.access(&c, "general"), ChannelAccess::NotJoined);
    set_rule(rule.unwrap()).await.unwrap();

    ann.engine.leave(&c.space).await.unwrap();
    ann.forgets(&c).await.unwrap();
    ann.join_uninvited(&c).await;
    assert_eq!(ann.access(&c, "general"), full());
}

/// What the engine notes in passing goes as well, and only what is about this
/// community.
#[tokio::test]
async fn the_engine_notes_nothing_about_it_any_more() {
    let c = Community::new("open").await;
    let other = Community::on(c.server.clone(), c.clock.clone(), "open").await;
    let ann = c.joined("ann").await;
    ann.engine.join(other.here()).await.unwrap();
    other.reconcile_join(&ann.id);
    ann.settle().await;
    // A channel that the community does not list any more.
    let former = |community: &Community| RoomId::new(format!("!former of {}", community.space));
    let noted = |inner: &Inner, community: &Community| {
        let (space, room) = (&community.space, community.room("general"));
        [
            inner.probed.contains(&former(community)),
            inner.followed.contains_key(space),
            inner.channel_of.contains_key(room),
            inner.invitations.contains_key(room),
            inner.doubtful.contains(room),
            inner.probed.contains(room),
            inner.gave_up.contains(room),
            inner.own_joins_put_off.contains_key(space),
            inner.back_from.contains_key(room),
            inner.joined_at.contains_key(room),
            inner.early.contains_key(space),
            inner.closings.contains_key(space),
            inner.backoff.keys().any(|(of, _)| of == space),
            inner.handles.values().any(|(of, _)| of == space),
            inner.handle_of.keys().any(|(of, _)| of == space),
        ]
    };
    for community in [&c, &other] {
        let (space, room) = (community.space.clone(), community.room("general").clone());
        assert!(!ann.engine.members(&space).unwrap().is_empty());
        let now = c.clock.now();
        let mut inner = ann.engine.lock();
        let channels = &mut inner.followed.get_mut(&space).unwrap().channels;
        let state = channels[&room];
        channels.insert(former(community), state);
        inner.probed.insert(former(community));
        inner.invitations.insert(room.clone(), None);
        inner.doubtful.insert(room.clone());
        inner.probed.insert(room.clone());
        inner.gave_up.insert(room.clone());
        let put_off = PutOff {
            refusals: 1,
            until: now,
        };
        inner.own_joins_put_off.insert(space.clone(), put_off);
        inner.back_from.insert(room.clone(), EventId::new("$join"));
        inner.joined_at.insert(room.clone(), now);
        inner.early.insert(space.clone(), BTreeSet::new());
        let content = closing(&space, SERVER, "refused", "$end", now, None);
        let closed = events::parse_application_closed(&content).unwrap();
        let closing = PendingClosing {
            sender: user("usir-service"),
            closed,
            received: now,
            again_at: now,
        };
        inner.closings.insert(space.clone(), closing);
        inner.backoff.insert((space, user("bob")), (1, now));
        assert_eq!(noted(&inner, community), [true; 15]);
    }
    ann.engine.leave(&c.space).await.unwrap();
    ann.forgets(&c).await.unwrap();
    let inner = ann.engine.lock();
    assert_eq!(noted(&inner, &c), [false; 15]);
    assert_eq!(noted(&inner, &other), [true; 15]);
}

/// The storage was full when the invitation ended that is all the phone has
/// of the community: whoever handed the item over does it again, and it is
/// gone then.
#[tokio::test]
async fn an_invitation_that_ended_is_gone_when_the_archive_works_again() {
    let c = Community::new("approval").await;
    let ann = c.member("ann").await;
    c.owner.invite(&c.space, &ann.id).await.unwrap();
    ann.settle().await;
    let ended = membership_event(&c, &ann.id, &user("owner"), "leave");
    ann.archive.fail_next_commit();
    ann.engine.handle(&ended).await.unwrap_err();
    assert_eq!(ann.state(&c), Some(CommunityState::Invited));
    ann.engine.handle(&ended).await.unwrap();
    ann.has_nothing_of(&c).await;
}
