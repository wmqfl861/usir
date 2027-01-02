// SPDX-License-Identifier: AGPL-3.0-only

//! What becomes of new cross-signing keys when the app is closed before the
//! server's answer to them is there.

use usir_types::MasterKey;
use usir_types::crypto::{CrossSigningReset, PrivateKeys};
use usir_types::matrix::codes;

use super::*;

const UPLOAD: &str = "device_signing/upload";

/// The first phone of an account, which has given that another identity and
/// has not heard whether the server took it.
struct Unanswered {
    server: Server,
    phone: Phone,
    /// The private keys from before.
    earlier: PrivateKeys,
    /// What the server showed then.
    shown: Map<String, Value>,
    /// The new identity.
    made: MasterKey,
}

impl Unanswered {
    /// The server has `heard` of the new identity.
    async fn new(heard: bool) -> Self {
        let server = Server::start();
        let phone = Phone::first(&server).await;
        let earlier = phone.client.export_private_keys().await.expect("the private keys");
        let shown = server.state().keys.cross_signing.clone();
        let made = phone.client.start_cross_signing_reset().await.expect("make the keys");
        server.state().breaks = Some((server.asked(UPLOAD), heard));
        let lost = phone.client.submit_cross_signing_reset().await;
        assert!(lost.expect_err("no answer").is_retryable());
        server.state().breaks = None;
        Self {
            server,
            phone,
            earlier,
            shown,
            made,
        }
    }

    /// The app is closed and opened again.
    async fn restarted(self) -> Self {
        let phone = self.phone.restarted(&self.server).await;
        Self { phone, ..self }
    }

    /// The phone sees the new identity, or else the one from before.
    fn shows(&self, is_new: bool) {
        let shown = self.shown.clone();
        self.server.show(OLD, move |keys| {
            if !is_new {
                keys.cross_signing = shown.clone();
            }
        });
    }

    async fn has(&self) -> Option<MasterKey> {
        self.phone.client.held_master_key().await.expect("read the keys")
    }

    /// No keys wait to go to the server, and none went there.
    async fn nothing_waits(&self, what: &str) {
        let before = self.server.asked(UPLOAD);
        let submitted = self.phone.client.submit_cross_signing_reset().await;
        let code = submitted.expect_err(what).code;
        assert_eq!(code, codes::CROSS_SIGNING_RESET_NOT_STARTED, "{what}");
        assert_eq!(self.server.asked(UPLOAD), before, "{what}");
    }

    async fn goes_on(&self, what: &str) {
        let submitted = self.phone.client.submit_cross_signing_reset().await;
        assert_eq!(submitted.expect(what), CrossSigningReset::Done, "{what}");
        assert!(self.phone.holds_the_identity().await, "{what}");
        assert_eq!(self.has().await.as_ref(), Some(&self.made), "{what}");
    }
}

/// The phone has the keys and takes them, as soon as the server shows that it
/// has the identity. Until then they are none of its own.
#[test]
fn a_reset_goes_on_after_the_app_was_closed() {
    usir_testkit::block_on(async {
        let reset = Unanswered::new(true).await.restarted().await;
        let own = reset.phone.client.own_cross_signing().await.expect("the identity");
        assert_eq!(own.master_key.as_ref(), Some(&reset.made));
        assert!(!own.has_private_keys && !own.device_signed, "{own:?}");
        assert_eq!(reset.has().await, None);
        let keys = reset.phone.client.export_private_keys().await.expect("what it has");
        assert!(keys.cross_signing.is_none());

        reset.goes_on("opened again").await;
        reset.restarted().await.nothing_waits("all done").await;
    });
}

/// The server has the identity later than the phone asks for it. Keys that
/// it does not show do not go out again by themselves.
#[test]
fn nothing_goes_on_before_the_server_shows_it() {
    usir_testkit::block_on(async {
        let reset = Unanswered::new(false).await.restarted().await;
        reset.nothing_waits("the server never heard of it").await;
        let own = reset.phone.client.own_cross_signing().await.expect("the identity");
        assert!(own.has_private_keys && own.master_key != Some(reset.made), "{own:?}");

        let reset = Unanswered::new(true).await;
        reset.shows(false);
        let reset = reset.restarted().await;
        reset.nothing_waits("not there yet").await;
        reset.shows(true);
        reset.goes_on("there now").await;
    });
}

/// The user has begun once more, or brought back the identity from before:
/// the keys without an answer are not needed any more.
#[test]
fn what_comes_after_it_takes_its_place() {
    usir_testkit::block_on(async {
        let reset = Unanswered::new(true).await.restarted().await;
        let next = reset.phone.client.start_cross_signing_reset().await;
        assert_ne!(next.expect("make other keys"), reset.made);
        reset.restarted().await.nothing_waits("another reset").await;

        let reset = Unanswered::new(true).await;
        reset.shows(false);
        let reset = reset.restarted().await;
        let brought = reset.phone.client.import_private_keys(&reset.earlier).await;
        brought.expect("the keys from before");
        assert!(reset.phone.holds_the_identity().await);
        reset.shows(true);
        reset.nothing_waits("the identity from before").await;
    });
}
