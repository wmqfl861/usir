// SPDX-License-Identifier: AGPL-3.0-only

//! `docs/protocol/wp6-communities.md` against the code. Others build their
//! apps from that document, without our code. So its examples are what this
//! crate reads and writes, the reasons it lists are all there are, and its
//! numbers are those of the code.

use serde_json::Value;

use super::*;
use crate::engine::pictures::REMEMBERED_FOR;
use crate::engine::profile::{CALM_AFTER, FIRST_LOOK, LOOK_SPREAD, MAX_LOOK_WAIT};
use crate::engine::reports::{REPORTS_PER_DAY, round_at};
use crate::events::{MAX_CLAIM_ID, MAX_COMMENT, MAX_NAME, ProfileChange};

const DOCUMENT: &str = include_str!("../../../../../docs/protocol/wp6-communities.md");

fn contract(schema: &str) -> Value {
    serde_json::from_str(schema).unwrap()
}

/// The example of `name` in the document.
fn example(name: &str) -> Value {
    let start = format!("<!-- example: {name} -->\n```json\n");
    let (_, rest) = DOCUMENT.split_once(&start).unwrap_or_else(|| panic!("{name}"));
    let (example, _) = rest.split_once("\n```\n").unwrap();
    serde_json::from_str(example).unwrap()
}

/// How the document writes `time`.
fn said(time: Duration) -> String {
    const MINUTE: u64 = 60;
    const HOUR: u64 = 60 * MINUTE;
    const DAY: u64 = 24 * HOUR;
    let seconds = time.as_secs();
    match seconds {
        0 => format!("{} 秒", time.as_secs_f64()),
        // One day is 24 小时.
        _ if seconds > DAY && seconds.is_multiple_of(DAY) => format!("{} 天", seconds / DAY),
        _ if seconds.is_multiple_of(HOUR) => format!("{} 小时", seconds / HOUR),
        _ if seconds.is_multiple_of(MINUTE) => format!("{} 分钟", seconds / MINUTE),
        _ => format!("{seconds} 秒"),
    }
}

#[test]
fn the_examples_are_what_this_crate_reads_and_writes() {
    // The number and what takes a message back are the core's (WP3), which
    // writes what their contracts say.
    const NUMBER: &str = "field.org.usir.number";
    const RECALL: &str = "org.usir.community.recall";
    let names = [NUMBER, RECALL, events::PROFILE, events::REPORT, events::REPORT_ACK];
    assert_eq!(DOCUMENT.matches("```json\n").count(), names.len());

    let numbers = contract(include_str!(
        "../../../../../contracts/events/community/field.org.usir.number.schema.json"
    ));
    let number = &example(NUMBER)["org.usir.number"];
    assert!(numbers["examples"].as_array().unwrap().contains(number), "{number}");
    let recalls = contract(include_str!(
        "../../../../../contracts/events/community/org.usir.community.recall.schema.json"
    ));
    let recall = example(RECALL);
    assert!(recalls["examples"].as_array().unwrap().contains(&recall), "{recall}");

    let profile = example(events::PROFILE);
    let name = events::parse_profile(&profile).displayname;
    let picture = events::parse_own_picture(&profile);
    let named = events::with_change(None, ProfileChange::Nickname(name.as_deref()));
    assert_eq!(
        events::with_change(Some(named), ProfileChange::Picture(picture.as_ref())),
        profile
    );

    let report = example(events::REPORT);
    let read = events::parse_report(&report).expect("a report");
    assert_eq!(events::report_content(&read), report);
    let ack = example(events::REPORT_ACK);
    assert_eq!(events::parse_report_ack(&ack).as_ref(), Some(&read.report_id));
    assert_eq!(events::report_ack_content(&read.report_id), ack);
}

#[test]
fn the_reasons_are_all_there_are() {
    let (_, row) = DOCUMENT.split_once("\n| `reason` | ").unwrap();
    let (row, _) = row.split_once('\n').unwrap();
    let reasons: Vec<&str> = row.split('`').skip(1).step_by(2).collect();
    let report = contract(include_str!(
        "../../../../../contracts/events/report/org.usir.report.schema.json"
    ));
    let listed = report["properties"]["reason"]["description"].as_str().unwrap();
    assert!(listed.contains(&format!(": {}. ", reasons.join(", "))), "{reasons:?}");
}

#[test]
fn the_numbers_are_those_of_the_code() {
    let (join, invite) = (RetryPolicy::RESTRICTED_JOIN, RetryPolicy::INVITATIONS);
    let sent = Timestamp::from_millis(0);
    let again = [1, 2, 3].map(|round| said(round_at(sent, round).saturating_duration_since(sent)));
    assert_eq!(round_at(sent, 4), round_at(round_at(sent, 3), 3));
    let after = said(RETRY_AFTER);
    let days = said(REPORT_SEEN_TO_FOR);
    for text in [
        // 3. Joining
        format!("过了 {}还没有等到邀请的频道", said(INVITED_WITHIN)),
        format!(
            "隔 {}再试，最多 {} 次",
            said(join.forbidden_wait),
            join.forbidden_retries
        ),
        format!("隔 {after}再来一轮，每次加倍，最多隔 {}", said(MAX_JOIN_WAIT)),
        format!("加入空间满 {}还没有等到的**聊天频道**", said(CHAT_FALLBACK_AFTER)),
        format!(
            "没有写就等 {}，最多等 {}",
            said(invite.rate_limited_wait),
            said(invite.max_wait)
        ),
        // 4. Handing over the earlier messages
        format!("重新打开以后接着发，最多 {}", said(CONTINUE_FOR)),
        format!("| {after}以后，每次加倍，最多隔 {} |", said(MAX_BACKOFF)),
        // 6. The nickname and the picture
        format!("名字最多 {MAX_NAME} 个字符"),
        format!("先等 {}，再加上 0 到 {}的随机时间", said(FIRST_LOOK), said(LOOK_SPREAD)),
        format!(
            "{}里一次又一次被盖掉的，等的时间每次加倍，最多 {}",
            said(CALM_AFTER),
            said(MAX_LOOK_WAIT)
        ),
        format!("最多 {MAX_CLAIM_ID} 个字符，和 `avatar_url` 一起写"),
        format!("{}里没有确认的，服务器自己删掉", said(REMEMBERED_FOR)),
        // 7. Reports
        format!("用户写的说明，最多 {MAX_COMMENT} 个字符"),
        format!(
            "满 {}、{}，以后每满 {}再发一次，满 {days}停下",
            again[0], again[1], again[2]
        ),
        format!("24 小时最多举报 {REPORTS_PER_DAY} 次"),
        format!("离开、被移出还不到 {days}"),
        format!("24 小时最多收下 {REPORTS_PER_DAY} 份新的"),
        // 9. All of them
        format!("| 不加密的社群，自己加入频道之前等多久 | {} |", said(INVITED_WITHIN)),
        format!(
            "| 加密的社群，自己加入聊天频道之前等多久 | {} |",
            said(CHAT_FALLBACK_AFTER)
        ),
        format!("| 接着发没有发完的邀请 | {} |", said(CONTINUE_FOR)),
        format!("| 在一个社群里用的名字 | {MAX_NAME} 个字符 |"),
        format!("| 头像传上去以后，多久没有确认就删掉 | {} |", said(REMEMBERED_FOR)),
        format!("| 举报的说明 | {MAX_COMMENT} 个字符 |"),
        format!("| 一个账号在一个社群里举报 | 24 小时 {REPORTS_PER_DAY} 次 |"),
        format!("| 举报没有人确认时，一共发多久 | {days} |"),
        format!("| 离开以后还能举报 | {days} |"),
    ] {
        assert!(DOCUMENT.contains(&text), "{text}");
    }
}
