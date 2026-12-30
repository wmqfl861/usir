// SPDX-License-Identifier: AGPL-3.0-only

//! What the server keeps about the account, written down for the user, who
//! has it without asking anybody (`getOwnData` in `client-governance.yaml`).

use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use serde_json::{Map, Value};
use usir_types::error::codes::M_UNKNOWN;
use usir_types::server_api::OwnDataPage;
use usir_types::{Clock, ErrorKind, Result, ServerApi, UsirError};

use super::Online;
use super::present::Calls;
use crate::disk::{NewFile, blocking};

/// More pages than anybody has: a server that never comes to an end does not
/// fill the phone.
const MAX_PAGES: usize = 10_000;

/// How long the app waits before it asks once more for a page that did not
/// come: longer every time, because a phone that goes from Wi-Fi to the mobile
/// network is without one for some seconds. An account can begin only a few
/// times an hour, so one that breaks off is not for nothing.
const PAUSES: [Duration; 3] = [Duration::from_secs(1), Duration::from_secs(3), Duration::from_secs(9)];

/// The longest that the server may ask for: it gives a long copy page by page,
/// about one a second.
const LONGEST_PAUSE: Duration = Duration::from_secs(10);

/// How many lists and objects may be in one another and still each have lines
/// of their own. The rest is on one line: each step takes room in every line
/// below it, and a page of nothing but brackets would fill the memory.
const DEEPEST: usize = 12;

/// Writes down what the server keeps about the account
/// ([`Online::own_data`]). It does not hold on to the app.
pub struct OwnDataCopy {
    calls: Calls,
    clock: Arc<dyn Clock>,
}

impl Online {
    /// For whoever wants a copy of what the server keeps about the account.
    pub fn own_data(&self) -> OwnDataCopy {
        OwnDataCopy {
            calls: self.calls(),
            clock: self.clock.clone(),
        }
    }
}

impl OwnDataCopy {
    /// Writes it to a file at `path`, where none is yet: one JSON object, with
    /// the sections of `OwnData` in the order in which they come. A suspended
    /// account gets it as well. As long as more is to come, `progress` hears
    /// how many bytes are there.
    ///
    /// There is no file after an error, and none when this is dropped. Fails
    /// with `USIR_CLIENT_NO_SESSION` without a login, and with
    /// `USIR_CLIENT_UNSUPPORTED` when the server is too old to tell.
    pub async fn write(self, path: PathBuf, progress: impl Fn(u64)) -> Result<()> {
        let clock = &*self.clock;
        self.calls
            .with(|modules| async move { write(&*modules.login.server, clock, path, progress).await })
            .await
    }
}

const STEP: &str = "write what the server keeps";

/// See [`OwnDataCopy::write`]; `server` has the login.
async fn write(server: &dyn ServerApi, clock: &dyn Clock, path: PathBuf, progress: impl Fn(u64)) -> Result<()> {
    let Some(mut page) = server.own_data(None).await? else {
        return Err(UsirError::unsupported("the server does not say what it keeps"));
    };
    let mut file = blocking(STEP, move || NewFile::create(path)).await?;
    let mut copy = Copy::default();
    let mut written = 0;
    for _ in 0..MAX_PAGES {
        let text = copy.add(page.sections)?;
        written += text.len() as u64;
        file = append(file, text).await?;
        let Some(cursor) = page.next_cursor else {
            file = append(file, copy.end()).await?;
            return blocking(STEP, move || file.keep()).await;
        };
        progress(written);
        page = page_from(server, &cursor, clock).await?;
    }
    Err(not_as_agreed("no end"))
}

/// The next page of a copy, which begins at `cursor`.
async fn page_from(server: &dyn ServerApi, cursor: &str, clock: &dyn Clock) -> Result<OwnDataPage> {
    let mut pauses = PAUSES.into_iter();
    loop {
        let refusal = match server.own_data(Some(cursor)).await {
            Ok(Some(page)) => return Ok(page),
            Ok(None) => return Err(not_as_agreed("only a part")),
            Err(refusal) => refusal,
        };
        let pause = match pauses.next() {
            Some(pause) if refusal.is_retryable() => pause,
            _ => return Err(refusal),
        };
        let wanted = Duration::from_millis(refusal.retry_after_ms.unwrap_or_default());
        clock.sleep(wanted.clamp(pause, LONGEST_PAUSE)).await;
    }
}

/// Writes `text` at the end of `file`, unless that would fill the phone.
async fn append(mut file: NewFile, text: String) -> Result<NewFile> {
    let written = blocking(STEP, move || {
        file.has_space(text.len() as u64)?;
        file.write(text.as_bytes())?;
        Ok(file)
    });
    written.await
}

/// The text of the object, which grows with every page. Nobody knows how long
/// it gets, so the phone never has more of it than one page.
#[derive(Default)]
struct Copy {
    /// The sections that are in it.
    names: HashSet<String>,
    /// The list that the next page may go on with, and whether it is empty so
    /// far.
    list: Option<(String, bool)>,
}

impl Copy {
    /// What a page with `sections` adds.
    fn add(&mut self, sections: Map<String, Value>) -> Result<String> {
        let mut text = String::new();
        let is_alone = sections.len() == 1;
        for (name, section) in sections {
            match section {
                Value::Array(items) if is_alone => self.go_on(&mut text, name, items)?,
                section => {
                    self.begin(&mut text, &name)?;
                    lay_out(&mut text, &section, 1);
                }
            }
        }
        Ok(text)
    }

    /// All of it is there.
    fn end(mut self) -> String {
        let mut text = String::new();
        self.end_list(&mut text);
        text.push_str(if self.names.is_empty() { "{}\n" } else { "\n}\n" });
        text
    }

    /// `items` of the list `name`, which has begun on the page before, or
    /// begins here.
    fn go_on(&mut self, text: &mut String, name: String, items: Vec<Value>) -> Result<()> {
        let mut is_empty = match self.list.take() {
            Some((list, is_empty)) if list == name => is_empty,
            another => {
                self.list = another;
                self.begin(text, &name)?;
                text.push('[');
                true
            }
        };
        for item in items {
            text.push_str(if is_empty { "\n    " } else { ",\n    " });
            lay_out(text, &item, 2);
            is_empty = false;
        }
        self.list = Some((name, is_empty));
        Ok(())
    }

    /// The name of the next section.
    fn begin(&mut self, text: &mut String, name: &str) -> Result<()> {
        self.end_list(text);
        text.push_str(if self.names.is_empty() { "{\n  " } else { ",\n  " });
        text.push_str(&Value::from(name).to_string());
        text.push_str(": ");
        match self.names.insert(name.to_owned()) {
            true => Ok(()),
            false => Err(not_as_agreed("a section twice")),
        }
    }

    fn end_list(&mut self, text: &mut String) {
        if let Some((_, is_empty)) = self.list.take() {
            text.push_str(if is_empty { "]" } else { "\n  ]" });
        }
    }
}

/// Adds `value` for people to read, which begins `level` steps from the edge.
/// A line break in a string is written as two characters.
fn lay_out(text: &mut String, value: &Value, level: usize) {
    let (brackets, parts): (_, Vec<_>) = match value {
        Value::Array(items) => (["[", "]"], items.iter().map(|item| (None, item)).collect()),
        Value::Object(fields) => (
            ["{", "}"],
            fields.iter().map(|(name, field)| (Some(name), field)).collect(),
        ),
        _ => return text.push_str(&value.to_string()),
    };
    if parts.is_empty() || level >= DEEPEST {
        return text.push_str(&value.to_string());
    }
    let edge = format!("\n{}", "  ".repeat(level));
    let mut before = brackets[0];
    for (name, part) in parts {
        text.push_str(before);
        text.push_str(&edge);
        text.push_str("  ");
        if let Some(name) = name {
            text.push_str(&Value::from(name.as_str()).to_string());
            text.push_str(": ");
        }
        lay_out(text, part, level + 1);
        before = ",";
    }
    text.push_str(&edge);
    text.push_str(brackets[1]);
}

/// The error of pages that do not make one copy.
fn not_as_agreed(what: &str) -> UsirError {
    let message = format!("{STEP}: not pages of this interface ({what})");
    UsirError::new(ErrorKind::Unavailable, M_UNKNOWN, message)
}

#[cfg(test)]
mod tests {
    use std::collections::VecDeque;
    use std::fs;
    use std::path::Path;
    use std::pin::pin;
    use std::sync::Mutex;

    use async_trait::async_trait;
    use serde_json::json;
    use tempfile::{TempDir, tempdir};
    use usir_testkit::clock::ManualClock;
    use usir_types::Timestamp;
    use usir_types::error::codes::M_LIMIT_EXCEEDED;
    use usir_types::server_api::ServerAddress;

    use super::*;
    use crate::test_phone::eventually;

    /// A server that has only these answers, and what it was asked.
    #[derive(Default)]
    struct Scripted {
        answers: Mutex<VecDeque<Result<Option<OwnDataPage>>>>,
        asked: Mutex<Vec<Option<String>>>,
    }

    #[async_trait]
    impl ServerApi for Scripted {
        fn address(&self) -> &ServerAddress {
            unreachable!("nobody asks")
        }

        fn server_time(&self) -> Option<Timestamp> {
            None
        }

        async fn own_data(&self, cursor: Option<&str>) -> Result<Option<OwnDataPage>> {
            self.asked.lock().unwrap().push(cursor.map(str::to_owned));
            let mut answers = self.answers.lock().unwrap();
            // The last one again and again.
            match answers.len() {
                1 => answers[0].clone(),
                _ => answers.pop_front().expect("an answer"),
            }
        }
    }

    impl Scripted {
        fn new(answers: impl IntoIterator<Item = Result<Option<OwnDataPage>>>) -> Self {
            Self {
                answers: Mutex::new(answers.into_iter().collect()),
                ..Self::default()
            }
        }

        /// How many times it was asked.
        fn asked(&self) -> usize {
            self.asked.lock().unwrap().len()
        }

        /// Has the copy written into `dir`. Time passes only while that waits
        /// for it: also says how long it took.
        async fn write(&self, dir: &Path) -> (Result<()>, Duration) {
            let start = Timestamp::from_millis(0);
            let clock = ManualClock::new(start);
            let mut written = pin!(write(self, &clock, dir.join("copy.json"), |_| ()));
            loop {
                tokio::select! {
                    biased;
                    done = &mut written => return (done, clock.now().saturating_duration_since(start)),
                    () = eventually(|| clock.pending_sleeps() > 0) => {
                        clock.advance_to_next();
                    }
                }
            }
        }
    }

    fn sections(page: Value) -> Map<String, Value> {
        serde_json::from_value(page).unwrap()
    }

    fn page(data: Value, next: Option<&str>) -> Result<Option<OwnDataPage>> {
        Ok(Some(OwnDataPage {
            sections: sections(data),
            next_cursor: next.map(str::to_owned),
        }))
    }

    fn files_in(dir: &TempDir) -> usize {
        fs::read_dir(dir).unwrap().count()
    }

    /// The server gives a long copy a page a second, and a connection can
    /// break off for a moment.
    #[tokio::test]
    async fn a_page_that_does_not_come_is_asked_for_again() {
        let wait = |ms: u64| Err(UsirError::new(ErrorKind::RateLimited, M_LIMIT_EXCEEDED, "").with_retry_after_ms(ms));
        let gone = || Err(UsirError::network("away"));
        let server = Scripted::new([
            page(json!({ "user_id": "@alice:example.org" }), Some("1")),
            wait(700),
            wait(5_000),
            gone(),
            page(json!({ "messages": ["一"] }), Some("2")),
            wait(60_000),
            page(json!({ "messages": ["二"] }), None),
        ]);
        let dir = tempdir().unwrap();
        let (written, took) = server.write(dir.path()).await;
        // Longer every time, and as long as the server says, within limits.
        assert_eq!((written, took), (Ok(()), Duration::from_secs(1 + 5 + 9 + 10)));
        let asked: Vec<_> = server.asked.lock().unwrap().iter().flatten().cloned().collect();
        assert_eq!(asked, ["1", "1", "1", "1", "2", "2"]);
        let copy = fs::read(dir.path().join("copy.json")).unwrap();
        let copy: Value = serde_json::from_slice(&copy).unwrap();
        assert_eq!(
            copy,
            json!({ "user_id": "@alice:example.org", "messages": ["一", "二"] })
        );
    }

    /// The user hears of it, and has no part of a copy.
    #[tokio::test]
    async fn a_copy_that_breaks_off_leaves_no_file() {
        let first = || page(json!({ "a": 1 }), Some("1"));
        let away = UsirError::network("away");
        let invalid = UsirError::invalid_input("the cursor");
        for (answers, expected, asked) in [
            (vec![Err(away.clone())], ErrorKind::Network, 1),
            (vec![first(), Err(away)], ErrorKind::Network, 5),
            (vec![first(), Err(invalid)], ErrorKind::InvalidInput, 2),
            // Nothing at all, and only the beginning.
            (vec![Ok(None)], ErrorKind::Unsupported, 1),
            (vec![first(), Ok(None)], ErrorKind::Unavailable, 2),
            (vec![first(), page(json!({ "a": 2 }), None)], ErrorKind::Unavailable, 2),
            (
                vec![page(json!({ "a": [] }), Some("1"))],
                ErrorKind::Unavailable,
                MAX_PAGES + 1,
            ),
        ] {
            let (server, dir) = (Scripted::new(answers), tempdir().unwrap());
            assert_eq!(server.write(dir.path()).await.0.unwrap_err().kind, expected);
            assert_eq!((server.asked(), files_in(&dir)), (asked, 0));
        }
    }

    /// Whoever shows how far it is hears of every page but the last. When they
    /// stop it, nothing stays.
    #[tokio::test]
    async fn the_app_hears_how_much_is_there_and_can_stop_it() {
        let first = || page(json!({ "a": 1 }), Some("1"));
        let server = Scripted::new([
            first(),
            page(json!({ "b": ["一"] }), Some("2")),
            page(json!({ "b": ["二"] }), None),
        ]);
        let (dir, clock, heard) = (tempdir().unwrap(), ManualClock::default(), Mutex::new(Vec::new()));
        let path = dir.path().join("copy.json");
        let listen = |bytes| heard.lock().unwrap().push(bytes);
        write(&server, &clock, path.clone(), listen).await.unwrap();
        let copy = fs::read_to_string(&path).unwrap();
        let until = |end: &str| (copy.find(end).unwrap() + end.len()) as u64;
        assert_eq!(*heard.lock().unwrap(), [until("1"), until("\"一\"")]);

        fs::remove_file(&path).unwrap();
        let server = Scripted::new([first(), Err(UsirError::network("away"))]);
        tokio::select! {
            biased;
            _ = write(&server, &clock, path, |_| ()) => unreachable!("it waits"),
            () = eventually(|| clock.pending_sleeps() > 0 && files_in(&dir) == 1) => {}
        }
        assert_eq!(files_in(&dir), 0);
    }

    #[tokio::test]
    async fn a_file_that_is_there_stays_as_it_is() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("copy.json");
        fs::write(&path, "another").unwrap();
        let server = Scripted::new([page(json!({ "a": 1 }), None)]);
        server.write(dir.path()).await.0.unwrap_err();
        assert_eq!(fs::read(path).unwrap(), b"another");
    }

    /// The text of a copy with `pages`.
    fn text(pages: impl IntoIterator<Item = Value>) -> Result<String> {
        let mut copy = Copy::default();
        let mut text = String::new();
        for page in pages {
            text.push_str(&copy.add(sections(page))?);
        }
        Ok(text + copy.end().as_str())
    }

    #[test]
    fn a_copy_reads_as_one_object() {
        let pages = [
            json!({ "profile": { "name": "小明\n二" }, "logins": [{ "kind": "email" }], "rooms": [] }),
            json!({ "files": [] }),
            json!({ "messages": ["一"] }),
            json!({ "messages": [] }),
            json!({ "messages": [{ "body": "二" }, "三"] }),
        ];
        let expected = r#"{
  "logins": [
    {
      "kind": "email"
    }
  ],
  "profile": {
    "name": "小明\n二"
  },
  "rooms": [],
  "files": [],
  "messages": [
    "一",
    {
      "body": "二"
    },
    "三"
  ]
}
"#;
        assert_eq!(text(pages).unwrap(), expected);
        assert_eq!(text([json!({}), json!({})]).unwrap(), "{}\n");
        assert_eq!(text([json!({}), json!({ "a": 1 })]).unwrap(), "{\n  \"a\": 1\n}\n");
    }

    /// What a server puts into one another takes no more room than a few
    /// steps from the edge: a page of brackets would fill the memory.
    #[test]
    fn what_lies_deep_is_on_one_line() {
        let mut deep = json!([1, { "a": 2 }]);
        for _ in 0..100 {
            deep = json!([deep]);
        }
        let copy = text([json!({ "deep": deep })]).unwrap();
        assert_eq!(serde_json::from_str::<Value>(&copy).unwrap()["deep"], deep);
        let longest = copy.lines().map(str::len).max().unwrap();
        let (inside, steps) = (deep.to_string().len() - 2 * (DEEPEST - 1), 2 * DEEPEST);
        assert_eq!(longest, steps + inside);
        assert_eq!(copy.lines().count(), 1 + 2 * (DEEPEST - 1) + 1 + 1);
    }

    /// Whatever a server calls its sections and writes into them, the file has
    /// all of it, and nothing twice.
    #[test]
    fn a_copy_has_everything_once() {
        let odd = json!({ "\"\n": { "a\n": ["\n", 1.5, null, true, {}] }, "": "\u{2028}" });
        let copy = text([odd.clone()]).unwrap();
        assert_eq!(serde_json::from_str::<Value>(&copy).unwrap(), odd);
        for twice in [
            vec![json!({ "a": 1 }), json!({ "a": 1 })],
            vec![json!({ "a": [1] }), json!({ "b": [] }), json!({ "a": [2] })],
            vec![json!({ "a": [1] }), json!({ "a": [2], "b": 1 })],
        ] {
            assert_eq!(text(twice).unwrap_err().kind, ErrorKind::Unavailable);
        }
    }
}
