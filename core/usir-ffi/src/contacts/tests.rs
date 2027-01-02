// SPDX-License-Identifier: AGPL-3.0-only

//! What the app shows of a contact, from what the servers do to what its page
//! says.

use std::time::Duration;

use serde_json::{Value, json};
use usir_security::declaration::DECLARATION_CTX;
use usir_security::provider::SetUp;
use usir_types::constants::WEBSITE_DOMAIN;
use usir_types::identity::IdentityPublicKey;
use usir_types::matrix::RoomProfile;
use usir_types::{CommunityRef, CryptoGateway, MatrixGateway};

use super::*;
use crate::api::app::{LinkEntry, LinkKind, UsirApp};
use crate::api::chats::ChatState;
use crate::api::security::SecurityApi;
use crate::session::tests::chats::{by_id, request};
use crate::session::tests::{Phone, World};

const ALICE: &str = "alice@mail.test";
const BOB: &str = "bob@mail.test";
const CAROL: &str = "carol@mail.test";
const DECLARATION: &str = "org.usir.identity";

impl Phone {
    fn security_api(&self) -> SecurityApi {
        SecurityApi::new(self.core.clone())
    }

    /// The one with that nickname in the member list of `community`.
    async fn finds(&self, community: &CommunityRef, nickname: &str) -> ContactRef {
        let ChatTarget::Member {
            community_id,
            member_id,
        } = self.member(community, nickname).await
        else {
            panic!("not from the member list");
        };
        ContactRef::Member {
            community_id,
            member_id,
        }
    }

    /// What the page of `contact` says.
    async fn looks_at(&self, contact: &ContactRef) -> ContactIdentity {
        self.asks_about(contact, None).await.unwrap()
    }

    async fn asks_about(&self, contact: &ContactRef, link: Option<&str>) -> Result<ContactIdentity, UsirError> {
        let link = link.map(str::to_owned);
        self.security_api().contact_identity(contact.clone(), link).await
    }

    async fn confirms(&self, contact: &ContactRef, seen: &ContactIdentity) -> Result<ContactIdentity, UsirError> {
        let shown = seen.shown.clone().expect("something to confirm");
        self.security_api().confirm_contact(contact.clone(), shown).await
    }

    /// The link whose QR code this phone shows.
    pub(crate) async fn link(&self) -> String {
        let link = self
            .core
            .online
            .with(|modules| async move { modules.identity.own_link().await });
        link.await.unwrap().expect("a link")
    }

    /// Scans a code with this link on the page for verifying `contact`.
    pub(crate) async fn scans(&self, contact: Option<&ContactRef>, link: &str) -> Result<LinkTarget, UsirError> {
        let app = UsirApp {
            core: self.core.clone(),
        };
        let entry = LinkEntry::InPersonScan {
            contact: contact.cloned(),
        };
        app.open_link(link.to_owned(), entry).await
    }

    /// What its profile declares about its key identity.
    pub(crate) async fn declaration(&self) -> Option<Value> {
        let read = self.core.online.with(|modules| async move {
            let matrix = &modules.login.device.matrix;
            matrix.profile_field(&modules.user_id, DECLARATION).await
        });
        read.await.unwrap()
    }
}

fn of_user(user: &str) -> ContactRef {
    ContactRef::User {
        user_id: user.to_owned(),
    }
}

fn of_chat(chat: &str) -> ContactRef {
    ContactRef::Chat {
        chat_id: chat.to_owned(),
    }
}

fn code<T>(result: Result<T, UsirError>) -> String {
    result.err().expect("an error").code
}

/// A regular account that nothing speaks against.
fn fine(user: &str) -> ContactIdentity {
    ContactIdentity {
        user_id: Some(user.to_owned()),
        kind: AccountKind::Regular,
        state: ContactIdentityState::Fine,
        verified_in_person: false,
        link_mismatch: false,
        not_as_scanned: false,
        shown: None,
        detail: None,
    }
}

const RESET: ContactIdentityState = ContactIdentityState::Changed {
    change: IdentityChange::Reset,
    was_verified_in_person: false,
};

mod found {
    //! What a check finds has one state each.

    use super::*;

    fn key(name: &str) -> MasterKey {
        MasterKey::new(name)
    }

    fn end(length: u32) -> ChainEnd {
        ChainEnd {
            length,
            key: IdentityPublicKey::new(format!("key{length}")),
        }
    }

    fn account() -> IdentityCheck {
        IdentityCheck {
            user_id: UserId::new("@bob:hs1.usir.test"),
            kind: identity::AccountKind::Regular,
            master_key: Some(key("now")),
            verified: false,
            verified_in_person: false,
            accepted: None,
            accepted_in_person: false,
            not_as_scanned: false,
            key_identity: None,
        }
    }

    /// A key identity that this phone knows, if it `is_known`.
    fn key_identity(declaration: DeclarationStatus, is_known: bool) -> IdentityCheck {
        let accounts = match is_known {
            true => KnownAccounts::This { others: Vec::new() },
            false => KnownAccounts::None,
        };
        IdentityCheck {
            kind: identity::AccountKind::Key,
            key_identity: Some(KeyIdentityCheck {
                declaration,
                remembered: is_known.then(|| end(0)),
                accounts,
            }),
            ..account()
        }
    }

    fn fails(reason: &str) -> IdentityCheck {
        let reason = reason.to_owned();
        key_identity(DeclarationStatus::Invalid { reason }, true)
    }

    fn holds(chain: ChainComparison, master_key: MasterKeyBinding) -> IdentityCheck {
        let declaration = DeclarationStatus::Valid {
            chain,
            presented: end(1),
            ts: 7,
            master_key,
        };
        key_identity(declaration, true)
    }

    fn elsewhere(chain: ChainComparison, rechecked: bool) -> IdentityCheck {
        let mut check = holds(chain, MasterKeyBinding::New);
        check.key_identity.as_mut().unwrap().accounts = KnownAccounts::Others {
            accounts: vec![UserId::new("@old:hs2.usir.test")],
            rechecked,
        };
        check
    }

    fn page(check: &IdentityCheck, registered: &Registered, is_overdue: bool) -> ContactIdentity {
        let contact = Contact {
            user: check.user_id.clone(),
            shows_id: true,
            is_there: true,
        };
        describe(&contact, check, registered, is_overdue)
    }

    /// The state of the page, whether there is something to confirm on it, and
    /// what it says for support.
    fn says(
        check: &IdentityCheck,
        registered: &Registered,
        is_overdue: bool,
    ) -> (ContactIdentityState, bool, Option<String>) {
        let page = page(check, registered, is_overdue);
        assert_eq!(page.verified_in_person, check.verified_in_person);
        assert_eq!(page.not_as_scanned, check.not_as_scanned);
        (page.state, page.shown.is_some(), page.detail)
    }

    #[test]
    fn a_state_for_everything_that_a_check_finds() {
        use ContactIdentityState::{Fine, NotSetUp, Unconfirmed, Unproven, Updating, Warning};
        let nothing = &Registered::Nothing;
        let now = &Registered::Key(key("now"));
        let another = &Registered::Key(key("before"));
        let asked = &Registered::Asked(key("before"));
        let changed = |change| ContactIdentityState::Changed {
            change,
            was_verified_in_person: false,
        };
        let accepted = |name: &str| IdentityCheck {
            accepted: Some(key(name)),
            ..account()
        };
        let warns = |reason| Warning { reason };
        let (new, same) = (ChainComparison::New, ChainComparison::Same);
        let extended = ChainComparison::Extended;
        for (check, registered, state, can_confirm, detail) in [
            // The servers alone vouch for an account like this.
            (account(), nothing, Fine, false, None),
            (account(), now, Fine, false, None),
            (account(), another, RESET, true, None),
            (account(), asked, RESET, true, None),
            (account(), &Registered::Lost, Unconfirmed, true, None),
            (accepted("now"), now, Fine, false, None),
            (accepted("before"), now, RESET, true, None),
            // A key identity does it itself.
            (holds(new, MasterKeyBinding::New), nothing, Fine, false, None),
            (holds(same, MasterKeyBinding::Accepted), now, Fine, false, None),
            (holds(same, MasterKeyBinding::Accepted), another, RESET, true, None),
            (
                holds(same, MasterKeyBinding::Accepted),
                &Registered::Lost,
                Unconfirmed,
                true,
                None,
            ),
            (
                holds(same, MasterKeyBinding::Changed),
                now,
                RESET,
                true,
                Some("changed"),
            ),
            (
                holds(extended, MasterKeyBinding::Changed),
                now,
                changed(IdentityChange::KeyReplaced),
                true,
                Some("extended"),
            ),
            (
                elsewhere(same, true),
                nothing,
                changed(IdentityChange::OtherAccount { rechecked: true }),
                true,
                None,
            ),
            (
                elsewhere(extended, false),
                nothing,
                changed(IdentityChange::OtherAccount { rechecked: false }),
                true,
                Some("extended"),
            ),
            (
                key_identity(DeclarationStatus::Missing, false),
                nothing,
                Unproven,
                false,
                Some("missing"),
            ),
            // Whatever is registered, there is nothing to confirm about these.
            (
                key_identity(DeclarationStatus::Missing, true),
                now,
                warns(WarningReason::NotRight),
                false,
                Some("missing"),
            ),
            (
                fails("bad_signature"),
                another,
                warns(WarningReason::NotRight),
                false,
                Some("bad_signature"),
            ),
            (
                fails("unsupported_version"),
                nothing,
                warns(WarningReason::UpdateNeeded),
                false,
                Some("unsupported_version"),
            ),
            (
                fails("master_key_mismatch"),
                now,
                Updating,
                false,
                Some("master_key_mismatch"),
            ),
            (
                holds(ChainComparison::Shorter, MasterKeyBinding::New),
                &Registered::Lost,
                warns(WarningReason::NotRight),
                false,
                Some("shorter"),
            ),
            (
                holds(ChainComparison::Forked, MasterKeyBinding::New),
                now,
                warns(WarningReason::KeyLeaked),
                false,
                Some("forked"),
            ),
            (
                holds(extended, MasterKeyBinding::Accepted),
                now,
                warns(WarningReason::NotRight),
                false,
                Some("extended"),
            ),
            (
                holds(same, MasterKeyBinding::Replayed),
                now,
                warns(WarningReason::NotRight),
                false,
                Some("replayed"),
            ),
        ] {
            let expected = (state, can_confirm, detail.map(str::to_owned));
            assert_eq!(says(&check, registered, false), expected, "{check:?} {registered:?}");
            // Time runs out only for who is making a new identity.
            let later = match state {
                Updating => (warns(WarningReason::NotRight), expected.1, expected.2),
                _ => expected,
            };
            assert_eq!(says(&check, registered, true), later, "{check:?} {registered:?}");
            // That the user scanned another one the page says as well. It is
            // all that changed where nothing else speaks against the account.
            let scanned = IdentityCheck {
                not_as_scanned: true,
                ..check.clone()
            };
            let (state, can_confirm, detail) = says(&check, registered, false);
            let expected = match check.verdict() {
                IdentityVerdict::NoObjection => (changed(IdentityChange::NotAsScanned), true, detail),
                _ => (state, can_confirm, detail),
            };
            assert_eq!(
                says(&scanned, registered, false),
                expected,
                "{scanned:?} {registered:?}"
            );
            // Nothing can be encrypted to who has no identity, whatever else
            // there is to say.
            let without = IdentityCheck {
                master_key: None,
                ..check
            };
            let (state, can_confirm, _) = says(&without, registered, false);
            assert_eq!((state, can_confirm), (NotSetUp, false), "{without:?}");
        }
    }

    #[test]
    fn the_page_tells_what_the_user_verified_in_person() {
        let was = |state| match state {
            ContactIdentityState::Changed {
                was_verified_in_person, ..
            } => was_verified_in_person,
            state => panic!("{state:?}"),
        };
        for in_person in [false, true] {
            // The identity from before.
            for check in [
                IdentityCheck {
                    accepted: Some(key("before")),
                    ..account()
                },
                holds(ChainComparison::Extended, MasterKeyBinding::Changed),
                elsewhere(ChainComparison::Same, true),
            ] {
                let check = IdentityCheck {
                    accepted_in_person: in_person,
                    ..check
                };
                assert_eq!(was(says(&check, &Registered::Nothing, false).0), in_person, "{check:?}");
            }
            // The one that there is now. Only a private chat had another.
            let check = IdentityCheck {
                accepted: Some(key("now")),
                accepted_in_person: in_person,
                verified_in_person: in_person,
                ..account()
            };
            let before = Registered::Key(key("before"));
            assert!(!was(says(&check, &before, false).0));
        }

        // Who has declared nothing and was met in person can be written to,
        // and is confirmed by nothing less.
        let met = IdentityCheck {
            verified: true,
            verified_in_person: true,
            ..key_identity(DeclarationStatus::Missing, false)
        };
        for registered in [Registered::Nothing, Registered::Key(key("now")), Registered::Lost] {
            let (state, can_confirm, _) = says(&met, &registered, false);
            assert_eq!((state, can_confirm), (ContactIdentityState::Unproven, false));
        }
        let (state, can_confirm, _) = says(&met, &Registered::Key(key("before")), false);
        assert_eq!((state, can_confirm), (RESET, false));
    }

    #[test]
    fn what_the_user_was_shown_comes_back_as_it_was() {
        for check in [account(), holds(ChainComparison::Extended, MasterKeyBinding::Changed)] {
            let shown = check.shown().unwrap();
            let again: Shown = serde_json::from_str(&Shown::from(shown.clone()).to_text()).unwrap();
            assert_eq!(ShownIdentity::from(again), shown);
        }
    }
}

#[tokio::test]
async fn a_link_names_the_identity_that_the_servers_show_or_not() {
    let world = World::new();
    let (alice, bob, carol) = (world.phone().await, world.phone().await, world.phone().await);
    let bobs_page = of_user("@bob:fake.usir.test");
    let nobody_is_there = alice.asks_about(&bobs_page, None).await;
    assert_eq!(nobody_is_there.unwrap_err(), UsirError::no_session());
    alice.chats_as(&world, ALICE).await;
    let b = bob.chats_as(&world, BOB).await;
    carol.chats_as(&world, CAROL).await;
    let bobs_page = of_user(&b);
    assert_eq!(alice.looks_at(&bobs_page).await, fine(&b));

    let bobs_link = bob.link().await;
    let app_link = bobs_link.replace(&format!("https://{WEBSITE_DOMAIN}/u#"), "usir://u#");
    assert_ne!(app_link, bobs_link);
    let mismatch = ContactIdentity {
        link_mismatch: true,
        ..fine(&b)
    };
    let forged = Site::OFFICIAL.user_link(&b, &[7; 32], None).unwrap();
    for (link, expected) in [
        (bobs_link.as_str(), &fine(&b)),
        (&format!(" {app_link}\n"), &fine(&b)),
        (&forged, &mismatch),
        // Nobody's, and somebody else's.
        ("Good morning", &mismatch),
        (&carol.link().await, &mismatch),
    ] {
        let seen = alice.asks_about(&bobs_page, Some(link)).await.unwrap();
        assert_eq!(&seen, expected, "{link}");
    }
}

#[tokio::test]
async fn an_account_without_an_identity_is_told_from_none() {
    let world = World::new();
    let alice = world.phone().await;
    alice.chats_as(&world, ALICE).await;
    let dave = of_user("@dave:fake.usir.test");
    let nobody = alice.asks_about(&dave, None).await;
    assert_eq!(nobody.unwrap_err().kind, ErrorKind::NotFound);

    let daves = world.matrix.logged_in_client("dave").await;
    let user = daves_id();
    world.matrix.set_global_name(&user, Some("Dave")).unwrap();
    let other = ContactIdentity {
        kind: AccountKind::Other,
        ..fine(user.as_str())
    };
    let not_set_up = ContactIdentity {
        state: ContactIdentityState::NotSetUp,
        ..other.clone()
    };
    assert_eq!(alice.looks_at(&dave).await, not_set_up);
    daves.bootstrap_cross_signing().await.unwrap();
    assert_eq!(alice.looks_at(&dave).await, other);

    // Without an answer the page says nothing about him.
    world.server.set_reachable(false);
    let unheard = alice.asks_about(&dave, None).await.unwrap_err();
    assert!(unheard.is_retryable(), "{unheard:?}");
}

fn daves_id() -> UserId {
    UserId::new("@dave:fake.usir.test")
}

#[tokio::test]
async fn the_user_confirms_what_the_page_showed() {
    let world = World::new();
    let (alice, bob) = (world.phone().await, world.phone().await);
    alice.chats_as(&world, ALICE).await;
    let b = bob.chats_as(&world, BOB).await;
    let chat = alice.chats().start_chat(request(by_id(&b), "Hello")).await.unwrap();
    let (page, by_chat) = (of_user(&b), of_chat(&chat));
    let first = alice.looks_at(&by_chat).await;
    assert_eq!(first, fine(&b));

    let user = UserId::new(&b);
    world.matrix.replace_identity(&user).unwrap();
    let seen = alice.looks_at(&by_chat).await;
    let shown = seen.shown.clone();
    assert_eq!(
        seen,
        ContactIdentity {
            state: RESET,
            shown,
            ..fine(&b)
        }
    );
    // It is another one again before she has answered.
    world.matrix.replace_identity(&user).unwrap();
    assert_eq!(alice.looks_at(&page).await.state, RESET);
    assert_eq!(code(alice.confirms(&by_chat, &seen).await), codes::CHECK_CHANGED);
    let nonsense = alice
        .security_api()
        .confirm_contact(by_chat.clone(), "yes".to_owned())
        .await;
    assert_eq!(code(nonsense), codes::CHECK_CHANGED);

    let seen = alice.looks_at(&page).await;
    assert_eq!(alice.confirms(&page, &seen).await.unwrap(), fine(&b));
    for page in [&by_chat, &page] {
        assert_eq!(alice.looks_at(page).await, fine(&b));
    }
    // The chat goes on.
    let mut list = alice.list();
    list.shows(|list| list[0].alerts.is_empty() && list[0].state == ChatState::Requested)
        .await;

    // Of these she was shown nothing.
    for (contact, kind) in [
        (of_chat("dm/!nowhere"), ErrorKind::NotFound),
        (of_user("@nobody:fake.usir.test"), ErrorKind::Conflict),
    ] {
        assert_eq!(
            alice.asks_about(&contact, None).await.unwrap_err().kind,
            ErrorKind::NotFound
        );
        assert_eq!(alice.confirms(&contact, &seen).await.unwrap_err().kind, kind);
    }
}

/// Somebody who only asked, or whom the user has blocked, could tell from a
/// question of this phone that it is in use.
#[tokio::test]
async fn no_server_hears_that_the_user_looks_at_a_stranger() {
    let world = World::new();
    let (alice, bob) = (world.phone().await, world.phone().await);
    let a = alice.chats_as(&world, ALICE).await;
    let b = bob.chats_as(&world, BOB).await;
    let chat = bob.chats().start_chat(request(by_id(&a), "Hello")).await.unwrap();
    let mut list = alice.list();
    list.shows(|list| !list.is_empty()).await;
    let pages = [of_user(&b), of_chat(&chat)];
    // The request was checked before it showed. What comes later she does not
    // ask about until she has answered.
    let is_another = || drop(world.matrix.replace_identity(&UserId::new(&b)).unwrap());
    is_another();
    for page in &pages {
        assert_eq!(alice.looks_at(page).await, fine(&b));
    }
    let api = alice.chats();
    let accepted = api.accept_request(chat.clone(), false).await;
    assert_eq!(code(accepted), usir_dm::codes::IDENTITY_UNCONFIRMED);
    let seen = alice.looks_at(&pages[1]).await;
    assert_eq!(seen.state, RESET);
    assert_eq!(alice.confirms(&pages[1], &seen).await.unwrap(), fine(&b));
    api.accept_request(chat.clone(), false).await.unwrap();
    is_another();
    for page in &pages {
        assert_eq!(alice.looks_at(page).await.state, RESET);
    }

    api.block_peer(chat.clone()).await.unwrap();
    world.server.set_reachable(false);
    for page in &pages {
        assert_eq!(alice.looks_at(page).await.state, RESET);
    }
    world.server.set_reachable(true);
    let carol = "@carol:fake.usir.test";
    api.block_account(by_id(carol)).await.unwrap();
    // This phone has never looked at her.
    let unknown = alice.asks_about(&of_user(carol), None).await;
    assert_eq!(unknown.unwrap_err().kind, ErrorKind::NotFound);
}

#[tokio::test]
async fn a_member_keeps_the_account_to_themselves() {
    let world = World::new();
    let (alice, bob) = (world.phone().await, world.phone().await);
    alice.chats_as(&world, ALICE).await;
    let b = bob.chats_as(&world, BOB).await;
    let community = alice.is_in_community(None, "Queen").await;
    bob.is_in_community(Some(&community), "Knight").await;
    let knight = alice.finds(&community, "Knight").await;
    let hidden = ContactIdentity {
        user_id: None,
        ..fine(&b)
    };
    assert_eq!(alice.looks_at(&knight).await, hidden);

    // He asks from the member list.
    let queen = bob.member(&community, "Queen").await;
    let chat = bob.chats().start_chat(request(queen, "Hello")).await.unwrap();
    alice.list().shows(|list| !list.is_empty()).await;
    for page in [&knight, &of_chat(&chat)] {
        assert_eq!(alice.looks_at(page).await, hidden);
    }
    alice.chats().accept_request(chat.clone(), false).await.unwrap();
    assert_eq!(alice.looks_at(&knight).await, hidden);
    assert_eq!(alice.looks_at(&of_chat(&chat)).await, fine(&b));

    let nobody = ContactRef::Member {
        community_id: community.id(),
        member_id: "nobody".to_owned(),
    };
    let gone = alice.asks_about(&nobody, None).await;
    assert_eq!(gone.unwrap_err().kind, ErrorKind::NotFound);

    // Of this one the servers say no more than of nobody. In the member list
    // he is there all the same.
    let dave = world.matrix.logged_in_client("dave").await;
    world.matrix.force_join(&community.space_id, &daves_id()).unwrap();
    let profile = RoomProfile {
        displayname: Some("Page".to_owned()),
        avatar_url: None,
    };
    dave.set_own_room_profile(&community.space_id, &profile).await.unwrap();
    let page = alice.finds(&community, "Page").await;
    let not_set_up = ContactIdentity {
        user_id: None,
        kind: AccountKind::Other,
        state: ContactIdentityState::NotSetUp,
        ..fine("")
    };
    assert_eq!(alice.looks_at(&page).await, not_set_up);
    let nobody = alice.asks_about(&of_user(daves_id().as_str()), None).await;
    assert_eq!(nobody.unwrap_err().kind, ErrorKind::NotFound);
}

#[tokio::test]
async fn a_scan_in_person_says_who_somebody_is() {
    let world = World::new();
    let (alice, bob, carol) = (world.phone().await, world.phone().await, world.phone().await);
    let a = alice.chats_as(&world, ALICE).await;
    let b = bob.chats_as(&world, BOB).await;
    let c = carol.chats_as(&world, CAROL).await;
    let chat = alice.chats().start_chat(request(by_id(&b), "Hello")).await.unwrap();
    let (by_chat, bobs_link) = (of_chat(&chat), bob.link().await);

    // Of the person whose page she came from, and nobody else.
    let another = LinkTarget::AnotherAccount { user_id: c.clone() };
    assert!(alice.scans(Some(&by_chat), &carol.link().await).await.unwrap() == another);
    assert!(!alice.looks_at(&of_user(&c)).await.verified_in_person);
    let own = LinkTarget::NotHere { kind: LinkKind::User };
    assert!(alice.scans(Some(&by_chat), &alice.link().await).await.unwrap() == own);
    let gone = alice.scans(Some(&of_chat("dm/!nowhere")), &bobs_link).await;
    assert_eq!(gone.err().unwrap().kind, ErrorKind::NotFound);
    assert!(!alice.looks_at(&by_chat).await.verified_in_person);

    let verified = |user: &str| ContactIdentity {
        verified_in_person: true,
        ..fine(user)
    };
    for (contact, link, user) in [(Some(&by_chat), &bobs_link, &b), (None, &carol.link().await, &c)] {
        let met = LinkTarget::VerifiedInPerson { user_id: user.clone() };
        assert!(alice.scans(contact, link).await.unwrap() == met);
        assert_eq!(alice.looks_at(&of_user(user)).await, verified(user));
    }
    assert!(!bob.looks_at(&of_user(&a)).await.verified_in_person);

    // Another identity is shown for him now. His code does not fit it, and
    // says so.
    world.matrix.replace_identity(&UserId::new(&b)).unwrap();
    let mismatch = alice.scans(Some(&by_chat), &bobs_link).await;
    assert_eq!(code(mismatch), codes::IN_PERSON_MISMATCH);
    let seen = alice.asks_about(&by_chat, Some(&bobs_link)).await.unwrap();
    assert!(seen.link_mismatch && !seen.verified_in_person);
    let was_met = ContactIdentityState::Changed {
        change: IdentityChange::Reset,
        was_verified_in_person: true,
    };
    assert_eq!(seen.state, was_met);

    // The page still says so when nobody has the code any more, until she
    // goes ahead.
    let seen = alice.looks_at(&by_chat).await;
    assert!(seen.not_as_scanned && !seen.link_mismatch);
    assert_eq!(seen.state, was_met);
    assert_eq!(alice.confirms(&by_chat, &seen).await.unwrap(), fine(&b));
    // Then the old code is all that speaks against him.
    let mismatch = alice.scans(None, &bobs_link).await;
    assert_eq!(code(mismatch), codes::IN_PERSON_MISMATCH);
    let seen = alice.looks_at(&by_chat).await;
    let not_as_scanned = ContactIdentity {
        state: ContactIdentityState::Changed {
            change: IdentityChange::NotAsScanned,
            was_verified_in_person: false,
        },
        not_as_scanned: true,
        shown: seen.shown.clone(),
        ..fine(&b)
    };
    assert_eq!(seen, not_as_scanned);
    assert_eq!(alice.confirms(&by_chat, &seen).await.unwrap(), fine(&b));

    world.server.set_reachable(false);
    let unheard = alice.scans(Some(&by_chat), &bobs_link).await;
    assert!(unheard.err().unwrap().is_retryable());
}

#[tokio::test]
async fn a_key_identity_proves_who_it_is() {
    let world = World::new();
    let (alice, kim) = (world.phone().await, world.phone().await);
    alice.chats_as(&world, ALICE).await;
    kim.sign_up().await;
    let k = kim.core.user_id().unwrap();
    let page = of_user(&k);
    // Kim's app publishes the declaration on its own. Until it is done with
    // that, it would also put right what happens to the declaration here.
    let published = kim.core.online.with(|modules| async move {
        let mut set_up = modules.set_up.clone();
        Ok(set_up.wait_for(|set_up| *set_up == Some(SetUp::Ready)).await.is_ok())
    });
    assert!(published.await.unwrap());
    let says = |state, detail: Option<&str>| ContactIdentity {
        kind: AccountKind::KeyIdentity,
        state,
        detail: detail.map(str::to_owned),
        ..fine(&k)
    };
    let kims_link = kim.link().await;
    let declaration = kim.declaration().await.expect("it was published");

    // The phone puts its declaration back after each change of its devices, and
    // there was one just now. So it goes, and only the server has a say in what
    // the profile declares.
    kim.core.account.log_out(true).await.unwrap();
    let profile = world
        .matrix
        .logged_in_client(UserId::new(&k).localpart().unwrap())
        .await;
    let declares = async |declaration: Option<Value>| {
        let set = profile.set_profile_field(DECLARATION, declaration).await;
        set.unwrap();
    };

    // Nothing proves it yet, except a meeting.
    declares(None).await;
    let unproven = says(ContactIdentityState::Unproven, Some("missing"));
    assert_eq!(alice.asks_about(&page, Some(&kims_link)).await.unwrap(), unproven);
    let met = LinkTarget::VerifiedInPerson { user_id: k.clone() };
    assert!(alice.scans(Some(&page), &kims_link).await.unwrap() == met);
    let met = ContactIdentity {
        verified_in_person: true,
        ..unproven
    };
    assert_eq!(alice.looks_at(&page).await, met);
    declares(Some(declaration.clone())).await;
    let proven = ContactIdentity {
        verified_in_person: true,
        ..says(ContactIdentityState::Fine, None)
    };
    assert_eq!(alice.asks_about(&page, Some(&kims_link)).await.unwrap(), proven);
    let another_key = {
        let Ok(usir_security::links::Link::User { master_key, .. }) = Site::OFFICIAL.parse(&kims_link) else {
            panic!("no user link");
        };
        Site::OFFICIAL.user_link(&k, &master_key, Some(&[7; 32])).unwrap()
    };
    let seen = alice.asks_about(&page, Some(&another_key)).await.unwrap();
    assert!(seen.link_mismatch);
    assert_eq!(code(alice.scans(None, &another_key).await), codes::IN_PERSON_MISMATCH);

    // From a version of the app that this one does not know.
    declares(Some(json!({"v": 2, "ctx": DECLARATION_CTX}))).await;
    let reason = WarningReason::UpdateNeeded;
    let warning = ContactIdentity {
        verified_in_person: true,
        ..says(ContactIdentityState::Warning { reason }, Some("unsupported_version"))
    };
    assert_eq!(alice.looks_at(&page).await, warning);
    let newer = alice.scans(Some(&page), &kims_link).await;
    assert_eq!(code(newer), usir_security::links::codes::NEWER_VERSION);

    // The server shows another identity with it. That it is newer is no
    // excuse.
    world.matrix.replace_identity(&UserId::new(&k)).unwrap();
    let mismatch = alice.scans(Some(&page), &kims_link).await;
    assert_eq!(code(mismatch), codes::IN_PERSON_MISMATCH);

    // It may be making a new identity right now, but not for ever.
    declares(Some(declaration)).await;
    let says = |state| ContactIdentity {
        not_as_scanned: true,
        ..says(state, Some("master_key_mismatch"))
    };
    let updating = says(ContactIdentityState::Updating);
    assert_eq!(alice.looks_at(&page).await, updating);
    world.clock.advance(Duration::from_secs(59));
    assert_eq!(alice.looks_at(&page).await, updating);
    world.clock.advance(Duration::from_secs(1));
    let reason = WarningReason::NotRight;
    let warning = says(ContactIdentityState::Warning { reason });
    for _ in 0..2 {
        assert_eq!(alice.looks_at(&page).await, warning);
    }
    let refused = alice
        .security_api()
        .confirm_contact(page.clone(), "{}".to_owned())
        .await;
    assert_eq!(code(refused), codes::CHECK_CHANGED);
}
