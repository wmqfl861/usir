// SPDX-License-Identifier: AGPL-3.0-only

//! The user goes on with another phone while something on the old one is only
//! half done: setting what brings the account back, or starting over. Only the
//! old phone knew where that broke off. The next one goes by what is noted in
//! the account (`identity.md`, "账号里记着什么能恢复它"): it does not say that
//! anything brings the account back unless it does.

use usir_types::crypto::RecoveryOutcome;

use super::super::verification::TIME_TO_HAND_OVER;
use super::moving::{backup_of, front_of, take};
use super::recovering::{
    OTHER_PASSWORD, PASSWORD, Real, alices_phone, brings_back, brings_back_the_keys, has, known, new_phone,
    opens_nothing, typed,
};
use super::setting_up::{with_the_words_of, write_message};
use super::verifying::Phones;
use super::*;
use crate::backup::origin::Origin;

/// How the keys of an account get to the next phone when the user types
/// nothing there.
#[derive(Clone, Copy, Debug)]
pub(super) enum Way {
    /// The old phone verifies the new one.
    OldPhone,
    /// The old phone makes a backup, which the new one takes.
    Backup,
}

pub(super) const BOTH_WAYS: [Way; 2] = [Way::OldPhone, Way::Backup];

/// The next phone of the account of `old`, which gets all that this has in one
/// of the ways, and has set up what it can. The old one is logged out.
pub(super) async fn next_phone<'a>(
    setup: &Setup<'a, RealIdentityHarness>,
    old: &Real<'_>,
    way: Way,
    seed: u64,
    what: &str,
) -> Real<'a> {
    let new = with_the_keys_of(setup, old, way, seed, what).await;
    assert_eq!(new.identity.set_up().await.expect(what), SetUp::Ready, "{what}");
    new
}

/// The same before that: it has the keys, and has looked at nothing yet.
pub(super) async fn with_the_keys_of<'a>(
    setup: &Setup<'a, RealIdentityHarness>,
    old: &Real<'_>,
    way: Way,
    seed: u64,
    what: &str,
) -> Real<'a> {
    let new = match &old.mnemonic {
        Some(_) => with_the_words_of(setup, old, seed).await,
        None => new_phone(setup, old, seed).await,
    };
    new.client.sync_once(Duration::ZERO).await.unwrap();
    match way {
        Way::OldPhone => {
            let phones = Phones::new(setup.harness, old, &new);
            let (mut on_new, mut on_old) = phones.compare().await;
            phones.confirm(&mut on_new, &mut on_old).await;
            if !on_new.is_done() {
                // The old phone has no record key to give.
                setup.harness.clock.advance(TIME_TO_HAND_OVER);
                phones.go_on(&mut on_new, &mut on_old).await;
            }
            assert!(on_new.is_done() && on_old.is_done(), "{what}");
        }
        Way::Backup => {
            let body = backup_of(old).await;
            let identity = Arc::new(restarted(&new.identity));
            let origin = identity.backup_origin(&front_of(&body)).await.expect(what);
            assert_eq!(origin, Origin::Own, "{what}");
            take(&identity, &body, origin).await.expect(what);
        }
    }
    old.client.log_out().await.unwrap();
    new
}

/// Which of the two passwords opens the default key.
async fn opens(phone: &Real<'_>, what: &str) -> &'static str {
    let default = phone.client.default_recovery_key().await.unwrap().expect(what);
    let opens = async |password| phone.client.opens(&typed(password, phone), &default).await.unwrap();
    match (opens(PASSWORD).await, opens(OTHER_PASSWORD).await) {
        (true, false) => PASSWORD,
        (false, true) => OTHER_PASSWORD,
        both => panic!("{what}: {both:?}"),
    }
}

/// Replacing a password broke off somewhere. The next phone says that one
/// brings the account back only when that is so, and setting it there brings
/// everything in order.
#[test]
fn a_password_set_by_half_counts_as_missing_there() {
    block_on(async {
        let mut missing = 0;
        for (way, heard) in BOTH_WAYS.into_iter().flat_map(|way| [(way, false), (way, true)]) {
            for answered in 0.. {
                let what = format!("{way:?}, {answered} answered, heard: {heard}");
                let harness = RealIdentityHarness::new();
                let setup = Setup::new(&harness);
                let alice = alices_phone(&setup, 2000).await;
                alice.identity.set_recovery(OTHER_PASSWORD).await.unwrap();
                let message = write_message(&alice).await;
                harness.network.break_after(answered, heard);
                let set = alice.identity.set_recovery(PASSWORD).await;
                if !harness.network.mend() {
                    set.unwrap();
                    break;
                }

                let next = next_phone(&setup, &alice, way, 2001, &what).await;
                next.identity.look_at_recovery().await.expect(&what);
                let knows = known(&next).await;
                if knows == has(Recovery::Password) {
                    let works = opens(&next, &what).await;
                    brings_back_the_keys(&setup, &next, works, &[&message], &what).await;
                } else {
                    assert_eq!(knows.expect(&what).has, Recovery::Missing, "{what}");
                    missing += 1;
                }
                next.identity.set_recovery(PASSWORD).await.expect(&what);
                brings_back(&setup, &next, PASSWORD, &[&message], &what).await;
                opens_nothing(&next, OTHER_PASSWORD, &what).await;
            }
        }
        assert!(missing > 10, "{missing}");
    });
}

/// The same, and the old phone is lost. The user is asked for what they know:
/// what opens the account brings everything back from then on, and nothing else
/// does. That phone says so, and has nothing to ask for.
#[test]
fn what_opens_the_account_there_counts_from_then_on() {
    block_on(async {
        let mut times = [0; 2];
        for heard in [false, true] {
            for answered in 0.. {
                let what = format!("{answered} answered, heard: {heard}");
                let harness = RealIdentityHarness::new();
                let setup = Setup::new(&harness);
                let alice = alices_phone(&setup, 2010).await;
                alice.identity.set_recovery(OTHER_PASSWORD).await.unwrap();
                let message = write_message(&alice).await;
                harness.network.break_after(answered, heard);
                let set = alice.identity.set_recovery(PASSWORD).await;
                if !harness.network.mend() {
                    set.unwrap();
                    break;
                }

                let next = new_phone(&setup, &alice, 2011).await;
                next.identity.look_at_recovery().await.expect(&what);
                assert_eq!(known(&next).await, has(Recovery::Password), "{what}");
                let mut both = [OTHER_PASSWORD, PASSWORD];
                let mut restored = next.identity.restore_keys(Some(both[0])).await;
                if let Err(error) = &restored {
                    assert_eq!(error.code, matrix_codes::RECOVERY_SECRET_WRONG, "{what}");
                    both.reverse();
                    restored = next.identity.restore_keys(Some(both[0])).await;
                }
                assert_eq!(restored.expect(&what), RecoveryOutcome::Complete, "{what}");
                times[usize::from(both[0] == PASSWORD)] += 1;
                alice.client.log_out().await.unwrap();
                assert_eq!(next.identity.set_up().await.expect(&what), SetUp::Ready, "{what}");
                for _ in 0..2 {
                    assert_eq!(known(&next).await, has(Recovery::Password), "{what}");
                    next.identity.look_at_recovery().await.expect(&what);
                }
                brings_back(&setup, &next, both[0], &[&message], &what).await;
                opens_nothing(&next, both[1], &what).await;
            }
        }
        assert!(times[0] > 5 && times[1] > 5, "{times:?}");
    });
}

/// The user goes back to the password from before while setting another one
/// has not come to its end, and that breaks off as well. The default key is
/// the one that was noted then, but it has not everything any more.
#[test]
fn going_back_by_half_counts_as_missing_there() {
    block_on(async {
        let mut missing = 0;
        for first in 0.. {
            let mut has_broken = false;
            for second in 0.. {
                let what = format!("{first} answered, then {second}");
                let harness = RealIdentityHarness::new();
                let setup = Setup::new(&harness);
                let alice = alices_phone(&setup, 2030).await;
                alice.identity.set_recovery(OTHER_PASSWORD).await.unwrap();
                harness.network.break_after(first, true);
                let _ = alice.identity.set_recovery(PASSWORD).await;
                has_broken = harness.network.mend();
                harness.network.break_after(second, true);
                let _ = alice.identity.set_recovery(OTHER_PASSWORD).await;
                if !harness.network.mend() || !has_broken {
                    break;
                }

                let next = next_phone(&setup, &alice, Way::Backup, 2031, &what).await;
                next.identity.look_at_recovery().await.expect(&what);
                if known(&next).await == has(Recovery::Password) {
                    let works = opens(&next, &what).await;
                    brings_back_the_keys(&setup, &next, works, &[], &what).await;
                } else {
                    missing += 1;
                }
            }
            if !has_broken {
                break;
            }
        }
        assert!(missing > 50, "{missing}");
    });
}
