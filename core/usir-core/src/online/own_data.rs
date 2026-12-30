// SPDX-License-Identifier: AGPL-3.0-only

//! What the server keeps about the account, written down for the user, who
//! has it without asking anybody (`getOwnData` in `client-governance.yaml`).

use std::collections::HashSet;
use std::path::PathBuf;
use std::time::Duration;

use serde_json::{Map, Value};
use usir_types::error::codes::M_UNKNOWN;
use usir_types::server_api::OwnDataPage;
use usir_types::{Clock, ErrorKind, Result, ServerApi, UsirError};

use super::Online;
use crate::disk::{NewFile, blocking};

/// More pages than anybody has: a server that never comes to an end does not
/// fill the phone.
const MAX_PAGES: usize = 10_000;

/// How often the app asks for a page that does not come. An account can begin
/// only a few times an hour, so one that breaks off is not for nothing.
const TRIES: u32 = 4;

/// The least time until it asks again, and the longest that the server may
/// ask for: it gives a long copy page by page, about one a second.
const PAUSE: Duration = Duration::from_secs(1);
const LONGEST_PAUSE: Duration = Duration::from_secs(10);

impl Online {
    /// Writes what the server keeps about the account to a file at `path`,
    /// where none is yet: one JSON object, with the sections of `OwnData` in
    /// the order in which they come. A suspended account gets it as well.
    /// `false` from a server that is too old to tell; there is no file then,
    /// and none after an error. Fails with `USIR_CLIENT_NO_SESSION` without a
    /// login.
    pub async fn write_own_data(&self, path: PathBuf) -> Result<bool> {
        let clock = self.clock.clone();
        self.with(|modules| async move { write(&*modules.login.server, &*clock, path).await })
            .await
    }
}

const STEP: &str = "write what the server keeps";

/// See [`Online::write_own_data`]; `server` has the login.
async fn write(server: &dyn ServerApi, clock: &dyn Clock, path: PathBuf) -> Result<bool> {
    let Some(mut page) = server.own_data(None).await? else {
        return Ok(false);
    };
    let mut file = blocking(STEP, move || NewFile::create(path)).await?;
    let mut copy = Copy::default();
    for _ in 0..MAX_PAGES {
        file = append(file, copy.add(page.sections)?).await?;
        let Some(cursor) = page.next_cursor else {
            file = append(file, copy.end()).await?;
            blocking(STEP, move || file.keep()).await?;
            return Ok(true);
        };
        page = page_from(server, &cursor, clock).await?;
    }
    Err(not_as_agreed("no end"))
}

/// The next page of a copy, which begins at `cursor`.
async fn page_from(server: &dyn ServerApi, cursor: &str, clock: &dyn Clock) -> Result<OwnDataPage> {
    let mut asked = 0;
    loop {
        let refusal = match server.own_data(Some(cursor)).await {
            Ok(Some(page)) => return Ok(page),
            Ok(None) => return Err(not_as_agreed("only a part")),
            Err(refusal) => refusal,
        };
        asked += 1;
        if asked == TRIES || !refusal.is_retryable() {
            return Err(refusal);
        }
        let wanted = Duration::from_millis(refusal.retry_after_ms.unwrap_or_default());
        clock.sleep(wanted.clamp(PAUSE, LONGEST_PAUSE)).await;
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
                    text.push_str(&indented(&section, 1));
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
            text.push_str(&indented(&item, 2));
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

/// `value` for people to read, its lines after the first one `level` steps
/// from the edge. A line break in a string is written as two characters.
fn indented(value: &Value, level: usize) -> String {
    let edge = format!("\n{}", "  ".repeat(level));
    format!("{value:#}").replace('\n', &edge)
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
        async fn write(&self, dir: &Path) -> (Result<bool>, Duration) {
            let start = Timestamp::from_millis(0);
            let clock = ManualClock::new(start);
            let mut written = pin!(write(self, &clock, dir.join("copy.json")));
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
            wait(3_000),
            gone(),
            page(json!({ "messages": ["一"] }), Some("2")),
            gone(),
            page(json!({ "messages": ["二"] }), None),
        ]);
        let dir = tempdir().unwrap();
        let (written, took) = server.write(dir.path()).await;
        // One second at least, and as long as the server says.
        assert_eq!((written, took), (Ok(true), Duration::from_secs(1 + 3 + 1 + 1)));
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

    #[tokio::test]
    async fn an_older_server_gives_none() {
        let (server, dir) = (Scripted::new([Ok(None)]), tempdir().unwrap());
        assert_eq!(server.write(dir.path()).await.0, Ok(false));
        assert_eq!(files_in(&dir), 0);
        // A file that is there stays as it is.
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
