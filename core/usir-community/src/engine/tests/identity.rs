// SPDX-License-Identifier: AGPL-3.0-only

//! Who gets the earlier messages: the identity of an account is checked
//! before this device approves, invites or completes it, and the keys go
//! only to devices of that identity, whatever the servers say later.

use futures::FutureExt;
use usir_testkit::identity::FakeDeclaration;
use usir_types::identity::{MnemonicLanguage, ScannedIdentity};

use super::*;
use crate::codes::{
    IDENTITY_CHANGED, IDENTITY_NO_RECORD, IDENTITY_NOT_SET_UP, IDENTITY_UNPROVEN, IDENTITY_UPDATING, IDENTITY_WARNING,
};

impl Community {
    /// A key identity on the community's server, with cross-signing and its
    /// declaration. The same `seed` makes the same keys.
    pub(super) async fn key_identity(&self, seed: u64) -> Member {
        let client = self.server.client();
        let identity = FakeIdentity::new(
            &self.identities,
            Arc::new(client.clone()),
            self.clock.clone(),
            Arc::new(SeededRng::new(seed)),
        );
        let new = identity.create_key_identity(SERVER, MnemonicLanguage::English);
        let id = new.await.unwrap().identity.user_id;
        let login = self.server.login_token(id.localpart().unwrap());
        client
            .login_with_token(&login.login_token, &login.device_id)
            .await
            .unwrap();
        client.bootstrap_cross_signing().await.unwrap();
        identity.publish_declaration().await.unwrap();
        let contacts = Contacts::new(&identity);
        let archive = Arc::new(MemoryArchive::new());
        Member::knowing(self, client, Arc::new(identity), contacts, archive, id)
    }

    /// The key identity `user` resets its cross-signing and declares the new
    /// master key.
    async fn renews(&self, user: &UserId) {
        let Some(FakeDeclaration::Signed { user_id, chain, ts, .. }) = self.identities.declaration(user) else {
            panic!("it declared one before");
        };
        let new_phone = self.server.replace_identity(user).unwrap();
        let master_key = new_phone.own_cross_signing().await.unwrap().master_key.unwrap();
        let declared = FakeDeclaration::Signed {
            user_id,
            chain,
            master_key,
            master_signed: true,
            ts: ts + 1,
        };
        self.identities.set_declaration(user, Some(declared));
    }

    /// `member` applied to the community, and `admin`'s app knows.
    async fn applied(&self, member: &Member, admin: &Member) {
        member.engine.apply(self.here(), None).await.unwrap();
        admin.settle().await;
    }

    /// `user` as the community's channels have them.
    pub(super) async fn channels_of(&self, user: &UserId) -> Vec<Option<Membership>> {
        let mut out = Vec::new();
        for (key, ..) in CHANNELS {
            out.push(membership_in(&self.owner, self.room(key), user).await);
        }
        out
    }
}

/// `admin` has a direct chat with `user`, for the master key that they use
/// now.
pub(super) async fn chats_with(admin: &Member, user: &UserId) {
    let checked = admin.identity.check_contact(user).await.unwrap();
    let registered = Registered::Key(checked.master_key.unwrap());
    admin.contacts.say(user, registered);
}

/// `admin` meets `user` and scans the code on their own phone, which shows
/// the master key that they use now.
async fn meets(admin: &Member, user: &UserId) {
    let checked = admin.identity.check_contact(user).await.unwrap();
    let scanned = ScannedIdentity {
        master_key: checked.master_key.unwrap(),
        current_key: None,
    };
    let check = admin.identity.verify_in_person(user, &scanned).await.unwrap();
    assert!(check.verified_in_person);
}

/// The code with which `admin`'s approval of `user` fails.
async fn refusal(c: &Community, admin: &Member, user: &UserId) -> (ErrorKind, String) {
    let e = admin.engine.approve(&c.space, user, &()).await.unwrap_err();
    for name in ["@", "!", ":", user.localpart().unwrap()] {
        assert!(!e.message.contains(name), "the app may log it: {e}");
    }
    (e.kind, e.code)
}

fn conflict(code: &str) -> (ErrorKind, String) {
    (ErrorKind::Conflict, code.to_owned())
}

/// The application of `member` still waits, and they are in no channel.
async fn still_applies(c: &Community, member: &UserId) {
    assert_eq!(membership_in(&c.owner, &c.space, member).await, Some(Membership::Knock));
    assert_eq!(c.channels_of(member).await, [None; 4]);
}

#[tokio::test]
async fn a_key_identity_with_its_declaration_is_approved() {
    let c = Community::new("approval").await;
    let owner = c.owner_app().await;
    let earlier = one_message_each(&c, &owner, "之前的消息").await;
    let kim = c.key_identity(1).await;
    c.applied(&kim, &owner).await;
    let sent = owner.engine.approve(&c.space, &kim.id, &()).await.unwrap();
    assert_eq!((sent.invited.len(), sent.stopped), (4, None));
    kim.settle().await;
    reads_every_channel(&c, &kim, &earlier).await;
}

/// The declaration is what ties the key identity to its devices: without it
/// the servers could name any. Seen on the contact's own phone, they are the
/// right ones.
#[tokio::test]
async fn a_key_identity_without_a_declaration_is_approved_only_after_meeting() {
    let c = Community::new("approval").await;
    let owner = c.owner_app().await;
    let kim = c.key_identity(1).await;
    c.identities.set_declaration(&kim.id, None);
    c.applied(&kim, &owner).await;
    assert_eq!(refusal(&c, &owner, &kim.id).await, conflict(IDENTITY_UNPROVEN));
    still_applies(&c, &kim.id).await;
    // Nothing the user could confirm.
    let e = owner.engine.confirm_identity(&kim.id).await.unwrap_err();
    assert_eq!(e.kind, ErrorKind::NotFound);

    let own = kim.identity.own_key_identity().await.unwrap().unwrap();
    let checked = owner.identity.last_check(&kim.id).await.unwrap().unwrap();
    let scanned = ScannedIdentity {
        master_key: checked.master_key.unwrap(),
        current_key: Some(own.current_key),
    };
    owner.identity.verify_in_person(&kim.id, &scanned).await.unwrap();
    let sent = owner.engine.approve(&c.space, &kim.id, &()).await.unwrap();
    assert_eq!(sent.stopped, None);
}

/// A server that puts itself in the place of a key identity cannot declare
/// its keys. For a minute that looks like a contact who just reset theirs.
#[tokio::test]
async fn a_server_posing_as_a_key_identity_gets_nothing() {
    let c = Community::new("approval").await;
    let owner = c.owner_app().await;
    let kim = c.key_identity(1).await;
    c.applied(&kim, &owner).await;
    c.server.replace_identity(&kim.id).unwrap();
    let updating = (ErrorKind::Unavailable, IDENTITY_UPDATING.to_owned());
    assert_eq!(refusal(&c, &owner, &kim.id).await, updating);
    c.clock.advance(Duration::from_secs(59));
    assert_eq!(refusal(&c, &owner, &kim.id).await, updating);
    c.clock.advance(Duration::from_secs(1));
    assert_eq!(refusal(&c, &owner, &kim.id).await, conflict(IDENTITY_WARNING));
    c.clock.advance(Duration::from_secs(600));
    assert_eq!(refusal(&c, &owner, &kim.id).await, conflict(IDENTITY_WARNING));
    assert_eq!(
        owner.engine.confirm_identity(&kim.id).await.unwrap_err().kind,
        ErrorKind::NotFound,
        "a warning is not confirmed away"
    );
    still_applies(&c, &kim.id).await;

    // Any other fault is a warning at once.
    let reason = "bad_signature".to_owned();
    c.identities
        .set_declaration(&kim.id, Some(FakeDeclaration::Invalid { reason }));
    assert_eq!(refusal(&c, &owner, &kim.id).await, conflict(IDENTITY_WARNING));
    // The minute starts anew with the next change.
    let declared = Some(FakeDeclaration::Invalid {
        reason: "master_key_mismatch".to_owned(),
    });
    c.identities.set_declaration(&kim.id, declared);
    assert_eq!(refusal(&c, &owner, &kim.id).await, updating);
}

/// The key identity reset its cross-signing and declared the new master key:
/// the user is asked once.
#[tokio::test]
async fn a_key_identity_with_new_keys_is_approved_after_confirming() {
    let c = Community::new("approval").await;
    let owner = c.owner_app().await;
    let kim = c.key_identity(1).await;
    owner.identity.check_contact(&kim.id).await.unwrap();
    c.renews(&kim.id).await;

    c.applied(&kim, &owner).await;
    assert_eq!(refusal(&c, &owner, &kim.id).await, conflict(IDENTITY_CHANGED));
    still_applies(&c, &kim.id).await;
    // That her chat with the admin has lost who it was with says less.
    owner.contacts.say(&kim.id, Registered::Lost);
    assert_eq!(refusal(&c, &owner, &kim.id).await, conflict(IDENTITY_CHANGED));

    // While the user looks at it, a check finds a forged declaration: there
    // is nothing to confirm any more.
    let declared = c.identities.declaration(&kim.id);
    let reason = "bad_signature".to_owned();
    c.identities
        .set_declaration(&kim.id, Some(FakeDeclaration::Invalid { reason }));
    owner.identity.check_contact(&kim.id).await.unwrap();
    let e = owner.engine.confirm_identity(&kim.id).await.unwrap_err();
    assert_eq!((e.kind, e.code), conflict(IDENTITY_CHANGED));
    assert_eq!(refusal(&c, &owner, &kim.id).await, conflict(IDENTITY_WARNING));
    c.identities.set_declaration(&kim.id, declared);

    assert_eq!(refusal(&c, &owner, &kim.id).await, conflict(IDENTITY_CHANGED));
    owner.engine.confirm_identity(&kim.id).await.unwrap();
    let sent = owner.engine.approve(&c.space, &kim.id, &()).await.unwrap();
    assert_eq!(sent.stopped, None);
}

#[tokio::test]
async fn an_account_without_an_encryption_identity_is_not_invited() {
    let c = Community::new("approval").await;
    let owner = c.owner_app().await;
    let dave = c.member("dave").await;
    c.applied(&dave, &owner).await;
    assert_eq!(refusal(&c, &owner, &dave.id).await, conflict(IDENTITY_NOT_SET_UP));
    still_applies(&c, &dave.id).await;
    let erin = c.member("erin").await;
    let e = owner.engine.invite(&c.space, &erin.id, &()).await.unwrap_err();
    assert_eq!(e.code, IDENTITY_NOT_SET_UP);
    assert_eq!(membership_in(&c.owner, &c.space, &erin.id).await, None);
}

/// A direct chat registered the contact with another master key than the
/// servers name now.
#[tokio::test]
async fn a_contact_whose_keys_changed_is_invited_only_after_confirming() {
    let c = Community::new("approval").await;
    let owner = c.owner_app().await;
    let dave = c.cross_signed_member("dave").await.id;
    chats_with(&owner, &dave).await;
    c.server.replace_identity(&dave).unwrap();

    let invite = || owner.engine.invite(&c.space, &dave, &());
    for _ in 0..2 {
        assert_eq!(invite().await.unwrap_err().code, IDENTITY_CHANGED);
    }
    assert_eq!(membership_in(&c.owner, &c.space, &dave).await, None);
    owner.engine.confirm_identity(&dave).await.unwrap();
    // The question was answered.
    let again = owner.engine.confirm_identity(&dave).await.unwrap_err();
    assert_eq!(again.kind, ErrorKind::NotFound);

    // Changed again since: what was confirmed is another one.
    c.server.replace_identity(&dave).unwrap();
    assert_eq!(invite().await.unwrap_err().code, IDENTITY_CHANGED);
    // And again while the user looked at the question.
    c.server.replace_identity(&dave).unwrap();
    owner.identity.check_contact(&dave).await.unwrap();
    let changed = owner.engine.confirm_identity(&dave).await.unwrap_err();
    assert_eq!(
        (changed.kind, changed.code.as_str()),
        (ErrorKind::Conflict, IDENTITY_CHANGED)
    );
    let again = owner.engine.confirm_identity(&dave).await.unwrap_err();
    assert_eq!(again.kind, ErrorKind::NotFound);

    assert_eq!(invite().await.unwrap_err().code, IDENTITY_CHANGED);
    owner.engine.confirm_identity(&dave).await.unwrap();
    assert_eq!(invite().await.unwrap().stopped, None);
}

/// A confirmation that cannot be saved — the phone is full — is not the
/// contact's identity changing: the error passes through as itself and the
/// question stays, so the user can confirm once there is room. (The app then
/// tells the user the phone is full, WP7.) WP6 2027-01-02.
#[tokio::test]
async fn a_full_phone_when_confirming_is_not_the_identity_changing() {
    let c = Community::new("approval").await;
    let owner = c.owner_app().await;
    let dave = c.cross_signed_member("dave").await.id;
    chats_with(&owner, &dave).await;
    c.server.replace_identity(&dave).unwrap();

    // The keys changed, so the user is asked to confirm.
    assert_eq!(
        owner.engine.invite(&c.space, &dave, &()).await.unwrap_err().code,
        IDENTITY_CHANGED
    );

    // Confirming it now finds no space to save it. That is its own error, not
    // "the identity changed", and the question is not closed.
    let full = UsirError::new(
        ErrorKind::Conflict,
        usir_types::archive::codes::STORAGE_FULL,
        "no space",
    );
    owner.identity.fail_next_confirm(full);
    let e = owner.engine.confirm_identity(&dave).await.unwrap_err();
    assert_eq!(
        (e.kind, e.code.as_str()),
        (ErrorKind::Conflict, usir_types::archive::codes::STORAGE_FULL)
    );

    // The question stayed: with room again, confirming goes through and the
    // invitation follows.
    owner.engine.confirm_identity(&dave).await.unwrap();
    assert_eq!(owner.engine.invite(&c.space, &dave, &()).await.unwrap().stopped, None);
}

#[tokio::test]
async fn a_contact_with_the_same_keys_is_not_asked_about() {
    let c = Community::new("approval").await;
    let owner = c.owner_app().await;
    let dave = c.cross_signed_member("dave").await.id;
    let erin = c.cross_signed_member("erin").await.id;
    // The chat with one says nothing about the other.
    chats_with(&owner, &dave).await;
    chats_with(&owner, &erin).await;
    c.server.replace_identity(&erin).unwrap();
    let sent = owner.engine.invite(&c.space, &dave, &()).await.unwrap();
    assert_eq!(sent.stopped, None);
    let e = owner.engine.invite(&c.space, &erin, &()).await.unwrap_err();
    assert_eq!(e.code, IDENTITY_CHANGED);

    // Once the user has seen the new keys on erin's own phone, it does not
    // matter that the chat registered others.
    meets(&owner, &erin).await;
    assert_eq!(owner.engine.invite(&c.space, &erin, &()).await.unwrap().stopped, None);
    // The question is closed.
    let e = owner.engine.confirm_identity(&erin).await.unwrap_err();
    assert_eq!(e.kind, ErrorKind::NotFound);
}

/// The admin met the applicant before, and has no chat with them. A server
/// that puts another identity in their place gets nothing for it.
#[tokio::test]
async fn an_applicant_met_before_whose_keys_changed_is_confirmed_first() {
    let c = Community::new("approval").await;
    let owner = c.owner_app().await;
    let dave = c.cross_signed_member("dave").await;
    meets(&owner, &dave.id).await;
    c.applied(&dave, &owner).await;
    c.server.replace_identity(&dave.id).unwrap();
    for _ in 0..2 {
        assert_eq!(refusal(&c, &owner, &dave.id).await, conflict(IDENTITY_CHANGED));
        still_applies(&c, &dave.id).await;
    }
    owner.engine.confirm_identity(&dave.id).await.unwrap();
    let sent = owner.engine.approve(&c.space, &dave.id, &()).await.unwrap();
    assert_eq!((sent.invited.len(), sent.stopped), (4, None));
}

/// Restored from the server only, a direct chat may have lost who the other
/// one is: nothing to compare with, but not a stranger either.
#[tokio::test]
async fn a_contact_whose_registration_is_lost_is_confirmed_first() {
    let c = Community::new("approval").await;
    let owner = c.owner_app().await;
    let dave = c.cross_signed_member("dave").await.id;
    let amy = c.cross_signed_member("amy").await.id;
    for contact in [&dave, &amy] {
        owner.contacts.say(contact, Registered::Lost);
        let e = owner.engine.invite(&c.space, contact, &()).await.unwrap_err();
        assert_eq!((e.kind, e.code), conflict(IDENTITY_NO_RECORD));
        assert_eq!(membership_in(&c.owner, &c.space, contact).await, None);
    }
    // The user vouches for one, and saw the other's own phone.
    owner.engine.confirm_identity(&amy).await.unwrap();
    meets(&owner, &dave).await;
    for contact in [&dave, &amy] {
        let sent = owner.engine.invite(&c.space, contact, &()).await.unwrap();
        assert_eq!(sent.stopped, None);
    }
}

/// While the direct chats cannot be asked, somebody the user knows would pass
/// for a stranger.
#[tokio::test]
async fn nobody_is_let_in_while_the_direct_chats_do_not_answer() {
    let c = Community::new("approval").await;
    let owner = c.owner_app().await;
    let dave = c.cross_signed_member("dave").await;
    c.applied(&dave, &owner).await;
    owner.contacts.broken.store(true, Ordering::SeqCst);
    let closed = UsirError::closed("the direct chats have ended");
    assert_eq!(refusal(&c, &owner, &dave.id).await, (closed.kind, closed.code));
    still_applies(&c, &dave.id).await;
    owner.contacts.broken.store(false, Ordering::SeqCst);
    let sent = owner.engine.approve(&c.space, &dave.id, &()).await.unwrap();
    assert_eq!(sent.stopped, None);
}

/// Halfway through the invitations the server names other devices: from there
/// on nothing goes out, not after a restart either, until an admin decides.
#[tokio::test]
async fn invitations_stop_when_the_keys_change_midway() {
    let c = Community::new("approval").await;
    let (owner, knobs) = c.owner_app_flaky().await;
    let dave = c.cross_signed_member("dave").await;
    c.applied(&dave, &owner).await;
    knobs.offline_after(1);
    let sent = owner.engine.approve(&c.space, &dave.id, &()).await.unwrap();
    assert_eq!(sent.invited, ["announcements"]);
    dave.settle().await;
    let now = c.clock.now();
    c.write_status(&[(&dave.id, now, &["files", "general", "talk"])]).await;
    owner.settle().await;
    let marks = |owner: &Member| {
        let waiting = owner.engine.waiting(&c.space).unwrap();
        assert_eq!(waiting.len(), 1);
        (waiting[0].continued_here, waiting[0].identity_changed)
    };
    assert_eq!(marks(&owner), (true, false));

    // The app restarts, and goes on by itself with what it checked before.
    let owner = owner.restart_flaky(&c, &knobs).await;
    owner.engine.begin().await.unwrap();
    owner.settle().await;
    c.server.replace_identity(&dave.id).unwrap();
    knobs.online();
    assert!(owner.hears_at_once(&c).await);
    assert_eq!(knobs.history_invites(), 1, "nothing for the new keys");
    assert_eq!(marks(&owner), (false, true));
    assert_eq!(owner.engine.next_deadline(), None);
    assert_eq!(c.channels_of(&dave.id).await[2..], [None, None]);

    // That stays so: over a restart, and for longer than it goes on with
    // others.
    let owner = owner.restart_flaky(&c, &knobs).await;
    owner.engine.begin().await.unwrap();
    owner.settle().await;
    c.clock.advance(CONTINUE_FOR + Duration::from_secs(1));
    owner.engine.tick().await.unwrap();
    assert_eq!(marks(&owner), (false, true));
    assert_eq!(knobs.history_invites(), 1);

    // The admin completes, is asked, and confirms.
    let users = std::slice::from_ref(&dave.id);
    let complete = || owner.engine.complete_invites(&c.space, users, &());
    let sent = complete().await.unwrap();
    let (key, error) = sent[0].1.stopped.clone().unwrap();
    assert_eq!((key.as_str(), error.code.as_str()), ("files", IDENTITY_CHANGED));
    assert_eq!(knobs.history_invites(), 1);
    assert_eq!(marks(&owner), (false, true));
    owner.engine.confirm_identity(&dave.id).await.unwrap();

    // From here the device goes on with him for another month, although the
    // network fails at once.
    knobs.offline_after(1);
    let sent = complete().await.unwrap();
    assert_eq!(sent[0].1.invited, ["files"]);
    assert_eq!(marks(&owner), (true, false));
    knobs.online();
    c.clock.advance(RETRY_AFTER);
    owner.engine.tick().await.unwrap();
    assert_eq!(knobs.history_invites(), 4);
    assert_eq!(marks(&owner), (false, false));

    // Done, but until the app closes it knows what the admin confirmed.
    c.server.replace_identity(&dave.id).unwrap();
    let sent = complete().await.unwrap();
    assert_eq!(sent[0].1.stopped.as_ref().unwrap().1.code, IDENTITY_CHANGED);
}

/// The same for a key identity that resets its cross-signing halfway: the
/// user is asked, and once is enough.
#[tokio::test]
async fn a_key_identity_with_new_keys_midway_is_confirmed_once() {
    let c = Community::new("approval").await;
    let (owner, knobs) = c.owner_app_flaky().await;
    let kim = c.key_identity(1).await;
    c.applied(&kim, &owner).await;
    knobs.offline_after(1);
    let sent = owner.engine.approve(&c.space, &kim.id, &()).await.unwrap();
    assert_eq!(sent.invited, ["announcements"]);
    kim.settle().await;
    c.write_status(&[(&kim.id, c.clock.now(), &["files", "general", "talk"])])
        .await;
    owner.settle().await;
    c.renews(&kim.id).await;
    knobs.online();
    c.clock.advance(RETRY_AFTER);
    owner.engine.tick().await.unwrap();
    assert_eq!(knobs.history_invites(), 1);

    owner.engine.confirm_identity(&kim.id).await.unwrap();
    let users = std::slice::from_ref(&kim.id);
    let sent = owner.engine.complete_invites(&c.space, users, &()).await.unwrap();
    assert_eq!((sent[0].1.invited.len(), &sent[0].1.stopped), (3, &None));
}

/// The keys change while the invitations go out. The call that notices asks
/// the user, and once is enough here too.
#[tokio::test]
async fn new_keys_in_the_middle_of_a_batch_are_confirmed_once() {
    for key_identity in [false, true] {
        let c = Community::new("approval").await;
        let owner = c.owner_app().await;
        let member = if key_identity {
            c.key_identity(1).await
        } else {
            c.cross_signed_member("dave").await
        };
        c.applied(&member, &owner).await;
        let changes = Midway::new(|| {
            if key_identity {
                c.renews(&member.id).now_or_never().expect("the fake waits for nothing");
            } else {
                c.server.replace_identity(&member.id).unwrap();
            }
        });
        let sent = owner.engine.approve(&c.space, &member.id, &changes).await.unwrap();
        assert_eq!(sent.invited, ["announcements"]);
        let (key, error) = sent.stopped.unwrap();
        assert_eq!((key.as_str(), error.code.as_str()), ("files", IDENTITY_CHANGED));

        owner.engine.confirm_identity(&member.id).await.unwrap();
        member.settle().await;
        c.write_status(&[(&member.id, c.clock.now(), &["files", "general", "talk"])])
            .await;
        owner.settle().await;
        assert!(owner.engine.waiting(&c.space).unwrap()[0].identity_changed);
        let users = std::slice::from_ref(&member.id);
        let sent = owner.engine.complete_invites(&c.space, users, &()).await.unwrap();
        assert_eq!((sent[0].1.invited.len(), &sent[0].1.stopped), (3, &None));
    }
}

/// What the check says then is what the call ends with. A key identity that
/// has not declared its new keys yet cannot be confirmed: this device goes
/// on by itself, and asks once the declaration is there.
#[tokio::test]
async fn new_keys_that_are_not_declared_yet_are_waited_for() {
    let c = Community::new("approval").await;
    let (owner, knobs) = c.owner_app_flaky().await;
    let kim = c.key_identity(1).await;
    c.applied(&kim, &owner).await;
    let changes = Midway::new(|| {
        c.server.replace_identity(&kim.id).unwrap();
    });
    let sent = owner.engine.approve(&c.space, &kim.id, &changes).await.unwrap();
    let (key, error) = sent.stopped.unwrap();
    assert_eq!(
        (key.as_str(), error.kind, error.code.as_str()),
        ("files", ErrorKind::Unavailable, IDENTITY_UPDATING)
    );
    kim.settle().await;
    c.write_status(&[(&kim.id, c.clock.now(), &["files", "general", "talk"])])
        .await;
    owner.settle().await;
    let marks = || {
        let waiting = owner.engine.waiting(&c.space).unwrap();
        (waiting[0].continued_here, waiting[0].identity_changed)
    };
    assert_eq!(marks(), (true, false));

    c.renews(&kim.id).await;
    c.clock.advance(RETRY_AFTER);
    owner.engine.tick().await.unwrap();
    assert_eq!(knobs.history_invites(), 1);
    assert_eq!(marks(), (false, true));
}

/// Nobody is asked about an account that passes when this device looks
/// again: because the user just met them, or because the server took back
/// what it said. The batch goes on, for the keys that passed. A server that
/// goes on contradicting itself stops it.
#[tokio::test]
async fn a_batch_goes_on_for_whoever_passes_the_second_look() {
    let c = Community::new("approval").await;
    let (owner, knobs) = c.owner_app_flaky().await;
    let dave = c.cross_signed_member("dave").await;
    c.applied(&dave, &owner).await;
    let changes = Midway::new(|| {
        c.server.replace_identity(&dave.id).unwrap();
        let met = meets(&owner, &dave.id);
        met.now_or_never().expect("the fake waits for nothing");
    });
    let sent = owner.engine.approve(&c.space, &dave.id, &changes).await.unwrap();
    assert_eq!((sent.invited.len(), sent.stopped), (4, None));

    for (name, times, invited) in [("erin", 1, 4), ("frank", 2, 0)] {
        let member = c.cross_signed_member(name).await;
        c.applied(&member, &owner).await;
        knobs.other_keys.store(times, Ordering::SeqCst);
        let sent = owner.engine.approve(&c.space, &member.id, &()).await.unwrap();
        assert_eq!(sent.invited.len(), invited, "{name}");
        let stopped = sent.stopped.map(|(key, error)| (key, error.code));
        let expected = (invited == 0).then(|| ("announcements".to_owned(), IDENTITY_CHANGED.to_owned()));
        assert_eq!(stopped, expected, "{name}");
        assert_eq!(knobs.other_keys.load(Ordering::SeqCst), 0);
    }
    assert_eq!(knobs.history_invites(), 8);
}

/// Whoever took the member's place halfway can ask the admin for a direct
/// chat as well. The chats then know the member by the new keys, before the
/// admin answers and after: that hides nothing.
#[tokio::test]
async fn a_chat_with_the_new_keys_does_not_hide_the_change() {
    let c = Community::new("approval").await;
    let (owner, knobs) = c.owner_app_flaky().await;
    let dave = c.cross_signed_member("dave").await;
    c.applied(&dave, &owner).await;
    knobs.offline_after(1);
    let sent = owner.engine.approve(&c.space, &dave.id, &()).await.unwrap();
    assert_eq!(sent.invited, ["announcements"]);
    dave.settle().await;
    c.write_status(&[(&dave.id, c.clock.now(), &["files", "general", "talk"])])
        .await;
    owner.settle().await;
    c.server.replace_identity(&dave.id).unwrap();
    chats_with(&owner, &dave.id).await;
    knobs.online();
    c.clock.advance(RETRY_AFTER);

    // Neither does this device go on by itself, nor for an admin who has not
    // confirmed the new keys.
    owner.engine.tick().await.unwrap();
    assert_eq!(knobs.history_invites(), 1);
    assert!(owner.engine.waiting(&c.space).unwrap()[0].identity_changed);
    let users = std::slice::from_ref(&dave.id);
    let complete = || owner.engine.complete_invites(&c.space, users, &());
    for known in [None, Some(Registered::Lost)] {
        if let Some(known) = known {
            owner.contacts.say(&dave.id, known);
        }
        let sent = complete().await.unwrap();
        assert_eq!(sent[0].1.stopped.as_ref().unwrap().1.code, IDENTITY_CHANGED);
    }
    assert_eq!(knobs.history_invites(), 1);

    owner.engine.confirm_identity(&dave.id).await.unwrap();
    let sent = complete().await.unwrap();
    assert_eq!((sent[0].1.invited.len(), &sent[0].1.stopped), (3, &None));
}

/// The invitations began while nothing was known about the contact. Now a
/// direct chat has registered another master key for them than the servers
/// name: this device does not go on by itself, nor for an admin who does not
/// confirm it.
#[tokio::test]
async fn invitations_stop_for_what_a_direct_chat_registered_since() {
    let c = Community::new("approval").await;
    let (owner, knobs) = c.owner_app_flaky().await;
    let dave = c.cross_signed_member("dave").await.id;
    let used = owner.identity.check_contact(&dave).await.unwrap().master_key;
    c.server.force_join(&c.space, &dave).unwrap();
    c.write_status(&[(&dave, c.clock.now(), EVERY)]).await;
    owner.settle().await;
    c.server.replace_identity(&dave).unwrap();
    knobs.offline_after(1);
    let users = std::slice::from_ref(&dave);
    let sent = owner.engine.complete_invites(&c.space, users, &()).await.unwrap();
    assert_eq!(sent[0].1.invited, ["announcements"]);

    owner.contacts.say(&dave, Registered::Key(used.unwrap()));
    knobs.online();
    c.clock.advance(RETRY_AFTER);
    owner.engine.tick().await.unwrap();
    assert_eq!(knobs.history_invites(), 1);
    assert!(owner.engine.waiting(&c.space).unwrap()[0].identity_changed);
    let sent = owner.engine.complete_invites(&c.space, users, &()).await.unwrap();
    let (key, error) = sent[0].1.stopped.clone().unwrap();
    assert_eq!((key.as_str(), error.code.as_str()), ("announcements", IDENTITY_CHANGED));
    assert_eq!(knobs.history_invites(), 1);

    // Confirmed for these invitations, it goes on after a restart as well,
    // whatever the chat registered.
    owner.engine.confirm_identity(&dave).await.unwrap();
    knobs.offline_after(1);
    let sent = owner.engine.complete_invites(&c.space, users, &()).await.unwrap();
    assert_eq!(sent[0].1.invited, ["files"]);
    let owner = owner.restart_flaky(&c, &knobs).await;
    owner.engine.begin().await.unwrap();
    knobs.offline_after(1);
    let sent = owner.engine.complete_invites(&c.space, users, &()).await.unwrap();
    assert_eq!(sent[0].1.invited, ["general"]);
    knobs.online();
    c.clock.advance(RETRY_AFTER);
    owner.engine.tick().await.unwrap();
    assert_eq!(knobs.history_invites(), 4);

    // What was confirmed was only that one.
    c.server.replace_identity(&dave).unwrap();
    let sent = owner.engine.complete_invites(&c.space, users, &()).await.unwrap();
    assert_eq!(sent[0].1.stopped.as_ref().unwrap().1.code, IDENTITY_CHANGED);
}

/// The other way round: the member has new keys, and the admin met them. This
/// device goes on by itself, for the new ones.
#[tokio::test]
async fn invitations_go_on_for_a_member_met_with_new_keys() {
    let c = Community::new("approval").await;
    let (owner, knobs) = c.owner_app_flaky().await;
    let dave = c.cross_signed_member("dave").await;
    c.applied(&dave, &owner).await;
    knobs.offline_after(1);
    owner.engine.approve(&c.space, &dave.id, &()).await.unwrap();
    dave.settle().await;
    c.write_status(&[(&dave.id, c.clock.now(), EVERY)]).await;
    owner.settle().await;
    c.server.replace_identity(&dave.id).unwrap();
    meets(&owner, &dave.id).await;
    knobs.online();
    c.clock.advance(RETRY_AFTER);
    owner.engine.tick().await.unwrap();
    assert_eq!(knobs.history_invites(), 4);
    assert!(!owner.engine.waiting(&c.space).unwrap()[0].identity_changed);
}

/// Before it goes on by itself it checks each member. One who does not pass
/// for now holds up nobody else, and is looked at again.
#[tokio::test]
async fn going_on_waits_only_for_the_member_who_does_not_pass() {
    let c = Community::new("approval").await;
    let (owner, knobs) = c.owner_app_flaky().await;
    let kim = c.key_identity(1).await;
    let dave = c.cross_signed_member("dave").await;
    for member in [&kim, &dave] {
        c.server.force_join(&c.space, &member.id).unwrap();
    }
    let now = c.clock.now();
    c.write_status(&[(&kim.id, now, EVERY), (&dave.id, now, EVERY)]).await;
    owner.settle().await;
    knobs.offline_after(0);
    for member in [&kim, &dave] {
        let users = std::slice::from_ref(&member.id);
        owner.engine.complete_invites(&c.space, users, &()).await.unwrap();
        c.clock.advance(Duration::from_secs(1));
    }
    knobs.online();
    let declaration = c.identities.declaration(&kim.id);
    c.identities.set_declaration(&kim.id, None);
    c.clock.advance(RETRY_AFTER);
    owner.engine.tick().await.unwrap();
    assert_eq!(c.channels_of(&kim.id).await, [None; 4]);
    assert_eq!(c.channels_of(&dave.id).await, [Some(Membership::Invite); 4]);
    let next = c.clock.now().saturating_add(RETRY_AFTER);
    assert_eq!(owner.engine.next_deadline(), Some(next));

    c.identities.set_declaration(&kim.id, declaration);
    c.clock.set(next);
    owner.engine.tick().await.unwrap();
    assert_eq!(c.channels_of(&kim.id).await, [Some(Membership::Invite); 4]);
}

/// Who a member is can take long to find out. One who was banned meanwhile,
/// or left, gets nothing.
#[tokio::test]
async fn a_member_who_is_out_once_the_check_is_done_gets_nothing() {
    for (completes, banned) in [(true, true), (true, false), (false, true), (false, false)] {
        let c = Community::new("approval").await;
        let (owner, knobs) = c.owner_app_flaky().await;
        let dave = c.cross_signed_member("dave").await;
        c.owner.invite(&c.space, &dave.id).await.unwrap();
        if completes {
            dave.client.join(&c.space).await.unwrap();
        }
        c.write_status(&[(&dave.id, c.clock.now(), EVERY)]).await;
        owner.settle().await;
        owner.contacts.stuck.store(true, Ordering::SeqCst);
        let users = std::slice::from_ref(&dave.id);
        let mut call: BoxFuture<'_, Result<Sent>> = if completes {
            Box::pin(async {
                let sent = owner.engine.complete_invites(&c.space, users, &()).await?;
                Ok(sent[0].1.clone())
            })
        } else {
            Box::pin(owner.engine.invite(&c.space, &dave.id, &()))
        };
        assert!(futures::poll!(call.as_mut()).is_pending());
        if banned {
            // The reconciler bans them from every channel as well.
            for room in std::iter::once(&c.space).chain(c.rooms.values()) {
                c.service.ban(room, &dave.id, None).await.unwrap();
            }
        } else {
            dave.client.leave(&c.space).await.unwrap();
        }
        owner.settle().await;
        owner.contacts.stuck.store(false, Ordering::SeqCst);
        let (key, error) = call.await.unwrap().stopped.unwrap();
        assert_eq!((key.as_str(), error.kind), ("announcements", ErrorKind::NotFound));
        assert_eq!(knobs.history_invites(), 0);
        let expected = banned.then_some(Membership::Ban);
        assert_eq!(c.channels_of(&dave.id).await, [expected; 4]);
        assert_eq!(owner.engine.next_deadline(), None);
    }
}

/// The same for one who is banned, or turns the invitation down, before the
/// admin's phone has the server's answer to it. One who only has not shown up
/// there as invited yet is no reason to stop.
#[tokio::test]
async fn someone_just_invited_who_is_out_again_gets_nothing() {
    for (earlier, then) in [
        (false, "nothing"),
        (true, "nothing"),
        (false, "invited"),
        (false, "banned"),
        (true, "left"),
    ] {
        let c = Community::new("approval").await;
        let (owner, knobs) = c.owner_app_flaky().await;
        let dave = c.cross_signed_member("dave").await;
        if earlier {
            c.server.force_join(&c.space, &dave.id).unwrap();
            dave.client.leave(&c.space).await.unwrap();
            owner.settle().await;
        }
        knobs.invites_unanswered.store(true, Ordering::SeqCst);
        let mut call = Box::pin(owner.engine.invite(&c.space, &dave.id, &()));
        assert!(futures::poll!(call.as_mut()).is_pending());
        assert_eq!(
            membership_in(&c.owner, &c.space, &dave.id).await,
            Some(Membership::Invite)
        );
        c.clock.advance(Duration::from_secs(1));
        match then {
            "banned" => c.service.ban(&c.space, &dave.id, None).await.unwrap(),
            "left" => dave.client.leave(&c.space).await.unwrap(),
            _ => {}
        }
        if then != "nothing" {
            owner.settle().await;
        }
        knobs.invites_unanswered.store(false, Ordering::SeqCst);
        let sent = call.await.unwrap();
        let goes_on = matches!(then, "nothing" | "invited");
        assert_eq!(sent.stopped.is_none(), goes_on, "{earlier} {then}");
        assert_eq!(knobs.history_invites(), if goes_on { 4 } else { 0 }, "{earlier} {then}");
    }
}

/// Once the list no longer names the member, there is nothing left to ask
/// about.
#[tokio::test]
async fn a_member_with_new_keys_is_forgotten_once_complete() {
    let c = Community::new("approval").await;
    let (owner, knobs) = c.owner_app_flaky().await;
    let dave = c.cross_signed_member("dave").await;
    c.applied(&dave, &owner).await;
    knobs.offline_after(1);
    owner.engine.approve(&c.space, &dave.id, &()).await.unwrap();
    knobs.online();
    dave.settle().await;
    c.write_status(&[(&dave.id, c.clock.now(), &["files"])]).await;
    owner.settle().await;
    c.server.replace_identity(&dave.id).unwrap();
    c.clock.advance(RETRY_AFTER);
    owner.engine.tick().await.unwrap();
    assert!(owner.engine.waiting(&c.space).unwrap()[0].identity_changed);
    // Another admin completed them.
    c.write_status(&[]).await;
    owner.settle().await;
    c.clock.advance(CONTINUE_FOR);
    owner.engine.tick().await.unwrap();
    c.write_status(&[(&dave.id, c.clock.now(), &["files"])]).await;
    owner.settle().await;
    assert!(!owner.engine.waiting(&c.space).unwrap()[0].identity_changed);
}

/// One member whose identity does not pass holds up nobody else, nor does
/// one whose server is down.
#[tokio::test]
async fn completing_goes_on_with_the_next_member() {
    let c = Community::new("approval").await;
    let (owner, knobs) = c.owner_app_flaky().await;
    let kim = c.key_identity(1).await;
    let lee = c.key_identity(2).await;
    let dave = c.cross_signed_member("dave").await;
    for member in [&kim, &lee, &dave] {
        c.server.force_join(&c.space, &member.id).unwrap();
    }
    let start = c.clock.now();
    let since = |s| start.saturating_add(Duration::from_secs(s));
    c.write_status(&[
        (&kim.id, since(0), EVERY),
        (&lee.id, since(1), EVERY),
        (&dave.id, since(2), EVERY),
    ])
    .await;
    owner.settle().await;
    // The profile of kim cannot be fetched, lee has none.
    c.identities.set_declaration(&lee.id, None);
    c.identities.set_reachable(SERVER, false);
    let users = [kim.id.clone(), lee.id.clone(), dave.id.clone()];
    let reporter = Recorder::default();
    let sent = owner
        .engine
        .complete_invites(&c.space, &users, &reporter)
        .await
        .unwrap();
    let stops: Vec<_> = sent
        .iter()
        .map(|(user, sent)| {
            (
                user.clone(),
                sent.invited.len(),
                sent.stopped.as_ref().map(|(_, e)| e.kind),
            )
        })
        .collect();
    assert_eq!(
        stops,
        [
            (kim.id.clone(), 0, Some(ErrorKind::Network)),
            (lee.id.clone(), 0, Some(ErrorKind::Network)),
            (dave.id.clone(), 4, None),
        ]
    );
    assert_eq!(reporter.seen().last(), Some(&(Step::Channels, 12, 12)));

    c.identities.set_reachable(SERVER, true);
    let sent = owner.engine.complete_invites(&c.space, &users[..2], &()).await.unwrap();
    assert_eq!(sent[0].1.stopped, None);
    let (key, error) = sent[1].1.stopped.clone().unwrap();
    assert_eq!(
        (key.as_str(), error.code.as_str()),
        ("announcements", IDENTITY_UNPROVEN)
    );
    assert_eq!(knobs.history_invites(), 8);
    // This device did not start on lee.
    let waiting = owner.engine.waiting(&c.space).unwrap();
    let of_lee = waiting.iter().find(|w| w.user_id == lee.id).unwrap();
    assert!(!of_lee.continued_here && !of_lee.identity_changed);
}

/// Everyone may join an open community, and there is nothing to hand over.
#[tokio::test]
async fn an_open_community_checks_nobody() {
    let c = Community::new("open").await;
    let owner = c.owner_app().await;
    let dave = c.member("dave").await;
    let kim = c.key_identity(1).await;
    c.identities.set_reachable(SERVER, false);
    for id in [&dave.id, &kim.id] {
        assert_eq!(owner.engine.invite(&c.space, id, &()).await.unwrap(), Sent::default());
        assert_eq!(membership_in(&c.owner, &c.space, id).await, Some(Membership::Invite));
    }
}

/// While the profile cannot be fetched, nobody is let in.
#[tokio::test]
async fn an_applicant_whose_profile_cannot_be_read_waits() {
    let c = Community::new("approval").await;
    let owner = c.owner_app().await;
    let kim = c.key_identity(1).await;
    c.applied(&kim, &owner).await;
    c.identities.set_reachable(SERVER, false);
    assert_eq!(refusal(&c, &owner, &kim.id).await.0, ErrorKind::Network);
    still_applies(&c, &kim.id).await;
    c.identities.set_reachable(SERVER, true);
    assert_eq!(
        owner.engine.approve(&c.space, &kim.id, &()).await.unwrap().stopped,
        None
    );
}

/// The check can take as long as a server does not answer: cancelled there,
/// nothing went out.
#[tokio::test]
async fn an_approval_is_cancelled_while_it_checks() {
    let c = Community::new("approval").await;
    let owner = c.owner_app().await;
    let dave = c.cross_signed_member("dave").await;
    c.applied(&dave, &owner).await;
    c.write_status(&[(&dave.id, c.clock.now(), EVERY)]).await;
    owner.contacts.stuck.store(true, Ordering::SeqCst);
    let users = std::slice::from_ref(&dave.id);
    let engine = &owner.engine;
    for completes in [false, true] {
        let reporter = Recorder::default();
        let mut call: BoxFuture<'_, Result<()>> = if completes {
            c.server.force_join(&c.space, &dave.id).unwrap();
            owner.settle().await;
            Box::pin(async { engine.complete_invites(&c.space, users, &reporter).await.map(|_| ()) })
        } else {
            Box::pin(async { engine.approve(&c.space, &dave.id, &reporter).await.map(|_| ()) })
        };
        assert!(futures::poll!(call.as_mut()).is_pending());
        reporter.cancel();
        let ended = call.now_or_never().expect("it ends at once");
        assert_eq!(ended.unwrap_err().kind, ErrorKind::Cancelled);
        assert_eq!(c.channels_of(&dave.id).await, [None; 4]);
    }
}

/// What a device has at hand stays on it: a new phone with a backup knows the
/// communities, but does not go on with the invitations of the old one, nor
/// takes the old one's open invitations for its own.
#[tokio::test]
async fn a_backup_takes_along_the_communities_but_not_what_is_at_hand() {
    let c = Community::new("approval").await;
    let (owner, knobs) = c.owner_app_flaky().await;
    let dave = c.cross_signed_member("dave").await;
    c.applied(&dave, &owner).await;
    knobs.offline_after(0);
    owner.engine.approve(&c.space, &dave.id, &()).await.unwrap();
    knobs.online();
    c.write_status(&[(&dave.id, c.clock.now(), EVERY)]).await;
    owner.settle().await;
    assert!(owner.engine.waiting(&c.space).unwrap()[0].continued_here);

    // What the archive has of the two kinds.
    let all = owner.archive.records(ARCHIVE_MODULE, "").await.unwrap();
    let keys: Vec<_> = all.iter().map(|(key, _)| key.clone()).collect();
    assert_eq!(keys, [format!("device/{}", c.space), format!("space/{}", c.space)]);
    let at_hand = String::from_utf8(all[0].1.clone()).unwrap();
    let carried = String::from_utf8(all[1].1.clone()).unwrap();
    assert!(at_hand.contains(dave.id.as_str()));
    assert!(!carried.contains("inviting") && !carried.contains("invitations") && !carried.contains("left\""));

    let backup = Arc::new(MemoryArchive::new());
    let record = Mutation::SetRecord {
        module: ARCHIVE_MODULE.to_owned(),
        key: all[1].0.clone(),
        value: Some(all[1].1.clone()),
    };
    backup.commit(vec![record]).await.unwrap();
    let phone = c.server.logged_in_client("owner").await;
    let phone = Member::new(&c, phone, backup, owner.id.clone());
    phone.engine.begin().await.unwrap();
    assert_eq!(phone.view(&c).state, CommunityState::Member);
    phone.settle().await;
    let waiting = phone.engine.waiting(&c.space).unwrap();
    assert!(!waiting[0].continued_here);
    assert_eq!(phone.engine.next_deadline(), None);

    // Nothing of it at hand any more, no record either.
    owner.engine.tick().await.unwrap();
    c.clock.advance(RETRY_AFTER);
    owner.engine.tick().await.unwrap();
    assert_eq!(knobs.history_invites(), 4);
    let left = owner.archive.records(ARCHIVE_MODULE, "device/").await.unwrap();
    let left = String::from_utf8(left[0].1.clone()).unwrap();
    assert!(!left.contains(dave.id.as_str()), "{left}");
}
