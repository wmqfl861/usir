// SPDX-License-Identifier: AGPL-3.0-only

//! The account's registrations for push, and its push rules.

use serde_json::json;
use usir_types::ErrorKind;
use usir_types::matrix::SyncItem;
use usir_types::push::{PushRule, PushRuleKind, Pusher};

use super::{MatrixHarness, TestAccount, sync_until};

/// The registration of the device of `account` for one push service. Its push
/// key is new, as on every phone.
fn pusher(account: &TestAccount, app_id: &str) -> Pusher {
    let data = json!({
        "url": "https://push.usir.test/_matrix/push/v1/notify",
        "format": "event_id_only",
        "org.matrix.msc4076.disable_badge_count": true,
        "endpoint": "https://service.usir.test/phone",
        "events_only": true,
    });
    let device = account.device_id();
    Pusher {
        app_id: app_id.to_owned(),
        pushkey: format!("{} {device}", account.user_id),
        app_display_name: "U社".to_owned(),
        device_display_name: "Pixel".to_owned(),
        profile_tag: Some(device.to_string()),
        lang: "zh-Hans".to_owned(),
        data: data.as_object().expect("an object").clone(),
    }
}

async fn registered(account: &TestAccount) -> Vec<Pusher> {
    let mut pushers = account.pushers.pushers().await.expect("list the registrations");
    pushers.sort_by(|a, b| (&a.app_id, &a.pushkey).cmp(&(&b.app_id, &b.pushkey)));
    pushers
}

async fn register(account: &TestAccount, pusher: &Pusher) {
    account.pushers.set_pusher(pusher).await.expect("register for push");
}

/// Every device of the account sees every registration as it was made, a
/// second one with the same key replaces the first, and ending one leaves the
/// others.
pub async fn push_registrations_belong_to_the_account(harness: &dyn MatrixHarness) {
    let phone = harness.new_account().await;
    let tablet = harness.new_device(&phone).await;
    assert_eq!(registered(&phone).await, []);

    let mut of_phone = pusher(&phone, "org.usir.app.android");
    let of_tablet = pusher(&tablet, "org.usir.app.unifiedpush");
    register(&phone, &of_phone).await;
    register(&tablet, &of_tablet).await;
    assert_eq!(registered(&tablet).await, [of_phone.clone(), of_tablet.clone()]);

    let moved = json!("https://service.usir.test/moved");
    of_phone.data.insert("endpoint".to_owned(), moved);
    of_phone.lang = "en".to_owned();
    register(&phone, &of_phone).await;
    assert_eq!(registered(&phone).await, [of_phone.clone(), of_tablet.clone()]);

    for _ in 0..2 {
        let ended = phone.pushers.remove_pusher(&of_phone.app_id, &of_phone.pushkey).await;
        ended.expect("a second time, too");
        assert_eq!(registered(&phone).await, std::slice::from_ref(&of_tablet));
    }
}

/// A phone that another account of the server registers gets no more signals
/// for the first one.
pub async fn phones_that_change_hands_are_registered_once(harness: &dyn MatrixHarness) {
    let before = harness.new_account().await;
    let after = harness.new_account().await;
    let phone = pusher(&before, "org.usir.app.android");
    register(&before, &phone).await;
    register(&after, &phone).await;
    assert_eq!(registered(&before).await, []);
    assert_eq!(registered(&after).await, [phone]);
}

/// What a device registered ends with its login, and what other devices of the
/// account did stays.
pub async fn push_ends_when_a_device_logs_out(harness: &dyn MatrixHarness) {
    let phone = harness.new_account().await;
    let tablet = harness.new_device(&phone).await;
    register(&phone, &pusher(&phone, "org.usir.app.android")).await;
    let of_tablet = pusher(&tablet, "org.usir.app.android");
    register(&tablet, &of_tablet).await;
    phone.matrix.log_out().await.expect("log out");
    assert_eq!(registered(&tablet).await, [of_tablet]);
}

/// A rule of `kind` for events of the type `event_type` that wakes a phone.
fn loud(kind: PushRuleKind, id: &str, event_type: &str) -> PushRule {
    PushRule {
        kind,
        id: id.to_owned(),
        conditions: vec![json!({ "kind": "event_match", "key": "type", "pattern": event_type })],
        actions: vec![json!("notify"), json!({ "set_tweak": "sound", "value": "default" })],
    }
}

async fn write_rule(account: &TestAccount, rule: &PushRule) {
    account.push_rules.set_push_rule(rule).await.expect("write a push rule");
}

async fn read_rule(account: &TestAccount, rule: &PushRule) -> Option<PushRule> {
    let found = account.push_rules.push_rule(rule.kind, &rule.id).await;
    found.expect("read a push rule")
}

/// Every device of the account reads a push rule as it was written, a second
/// one with the same kind and name takes the place of the first, and removing
/// one leaves the others. Other accounts have their own.
pub async fn push_rules_hold_for_the_whole_account(harness: &dyn MatrixHarness) {
    let phone = harness.new_account().await;
    let tablet = harness.new_device(&phone).await;
    let somebody = harness.new_account().await;
    let first = loud(PushRuleKind::Underride, "org.usir.test", "org.usir.test.first");
    let same_name = loud(PushRuleKind::Override, "org.usir.test", "org.usir.test.other");
    let quiet = PushRule {
        kind: PushRuleKind::Room,
        id: "!quiet:usir.test".to_owned(),
        conditions: Vec::new(),
        actions: Vec::new(),
    };
    let rules = [&first, &same_name, &quiet];
    for rule in rules {
        assert_eq!(read_rule(&phone, rule).await, None);
    }
    for rule in rules {
        write_rule(&phone, rule).await;
    }
    for rule in rules {
        assert_eq!(read_rule(&tablet, rule).await.as_ref(), Some(rule));
        assert_eq!(read_rule(&somebody, rule).await, None);
    }

    let mut second = loud(PushRuleKind::Underride, "org.usir.test", "org.usir.test.second");
    second.actions.pop();
    write_rule(&tablet, &second).await;
    for _ in 0..2 {
        let removed = phone.push_rules.remove_push_rule(quiet.kind, &quiet.id).await;
        removed.expect("a second time, too");
        assert_eq!(read_rule(&phone, &quiet).await, None);
        assert_eq!(read_rule(&phone, &first).await.as_ref(), Some(&second));
        assert_eq!(read_rule(&phone, &same_name).await.as_ref(), Some(&same_name));
    }
}

/// A push rule that another app of the account switched off is as good as
/// none. Writing it again switches it on.
pub async fn push_rules_that_are_switched_off_count_as_none(harness: &dyn MatrixHarness) {
    let phone = harness.new_account().await;
    let rule = loud(PushRuleKind::Underride, "org.usir.test", "org.usir.test.first");
    write_rule(&phone, &rule).await;
    harness.switch_push_rule_off(&phone, rule.kind, &rule.id).await;
    assert_eq!(read_rule(&phone, &rule).await, None);
    write_rule(&phone, &rule).await;
    assert_eq!(read_rule(&phone, &rule).await.as_ref(), Some(&rule));

    harness.switch_push_rule_off(&phone, rule.kind, &rule.id).await;
    let removed = phone.push_rules.remove_push_rule(rule.kind, &rule.id).await;
    removed.expect("remove a rule that is off");
    write_rule(&phone, &rule).await;
    assert_eq!(read_rule(&phone, &rule).await.as_ref(), Some(&rule));
}

/// The rules that every account has from the start are none of the app's, and
/// neither is one with another name.
pub async fn push_rules_need_a_name_of_the_app(harness: &dyn MatrixHarness) {
    let phone = harness.new_account().await;
    let names = [
        (PushRuleKind::Underride, ".m.rule.message"),
        (PushRuleKind::Override, "com.example.rule"),
        (PushRuleKind::Room, "org.usir.test"),
        (PushRuleKind::Underride, "org.usir.a/b"),
    ];
    for (kind, id) in names {
        let refused = [
            phone.push_rules.push_rule(kind, id).await.map(drop),
            phone.push_rules.set_push_rule(&loud(kind, id, "org.usir.test")).await,
            phone.push_rules.remove_push_rule(kind, id).await,
        ];
        for result in refused {
            assert_eq!(result.expect_err(id).kind, ErrorKind::InvalidInput);
        }
    }
}

/// The rules that `account` has from its syncs, by name.
async fn synced_rules(account: &TestAccount) -> Option<Vec<PushRule>> {
    let synced = account.push_rules.synced_push_rules().await;
    let mut rules = synced.expect("the push rules of the last sync")?;
    rules.sort_by(|a, b| a.id.cmp(&b.id));
    Some(rules)
}

/// Syncs `account` until it has `rules`. It hears of it before that.
async fn sync_rules(harness: &dyn MatrixHarness, account: &TestAccount, rules: &[&PushRule]) {
    let expected: Vec<PushRule> = rules.iter().copied().cloned().collect();
    let news = |item: &SyncItem| (*item == SyncItem::PushRules).then_some(());
    for _ in 0..harness.max_syncs() {
        sync_until(harness, account, "the push rules", news).await;
        if synced_rules(account).await.as_ref() == Some(&expected) {
            return;
        }
    }
    panic!("other push rules: {:?}", synced_rules(account).await);
}

/// Each device of the account hears of it when the push rules change, and has
/// those of the app that are on without asking, also when it is opened again.
/// What it has written itself is among them after the next sync.
pub async fn push_rules_come_with_the_syncs(harness: &dyn MatrixHarness) {
    let phone = harness.new_account().await;
    assert_eq!(synced_rules(&phone).await, None);
    let items = phone.matrix.sync_once(harness.sync_timeout()).await.expect("sync");
    assert!(!items.contains(&SyncItem::PushRules), "none of them is the app's");
    assert_eq!(synced_rules(&phone).await, Some(Vec::new()));

    let quiet = PushRule {
        kind: PushRuleKind::Room,
        id: "!quiet:usir.test".to_owned(),
        conditions: Vec::new(),
        actions: Vec::new(),
    };
    let loud = loud(PushRuleKind::Underride, "org.usir.test", "org.usir.test.first");
    write_rule(&phone, &quiet).await;
    write_rule(&phone, &loud).await;
    assert_eq!(synced_rules(&phone).await, Some(Vec::new()));
    sync_rules(harness, &phone, &[&quiet, &loud]).await;
    let tablet = harness.new_device(&phone).await;
    sync_rules(harness, &tablet, &[&quiet, &loud]).await;
    let phone = harness.reopen(phone).await;
    assert_eq!(synced_rules(&phone).await, Some(vec![quiet.clone(), loud.clone()]));

    harness.switch_push_rule_off(&phone, loud.kind, &loud.id).await;
    for device in [&phone, &tablet] {
        sync_rules(harness, device, &[&quiet]).await;
    }
    let removed = tablet.push_rules.remove_push_rule(quiet.kind, &quiet.id).await;
    removed.expect("remove a push rule");
    for device in [&phone, &tablet] {
        sync_rules(harness, device, &[]).await;
    }
}
