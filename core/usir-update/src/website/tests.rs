// SPDX-License-Identifier: AGPL-3.0-only

//! The app and a website on this machine, which has no certificate.

use std::collections::{HashMap, VecDeque};
use std::mem;

use ed25519_dalek::SigningKey;
use serde_json::{Value as Json, json};
use sha2::{Digest as _, Sha256};
use tempfile::TempDir;
use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
use tokio::net::{TcpListener, TcpStream};
use usir_security::canonical_json::Value;
use usir_security::signing;
use usir_testkit::clock::ManualClock;
use usir_types::error::codes::{M_UNKNOWN, NOT_FOUND};

use super::*;

const LIST: &str = "/android/release.json";
const PACKAGE: &str = "/android/usir.apk";

/// The version code of the app that is there.
const OLD: u64 = 11;
/// The version code of the list.
const NEW: u64 = 12;

/// The clock of the tests starts then.
const NOW: i64 = 1_797_465_600_000;

const HOUR: Duration = Duration::from_secs(60 * 60);
const DAY: Duration = Duration::from_secs(24 * 60 * 60);

/// A release key by its name.
fn key(name: u8) -> SigningKey {
    SigningKey::from_bytes(&[name; 32])
}

/// `fields`, signed with the key `name`.
fn signed(fields: &Json, name: u8) -> Json {
    let value = Value::from_json(fields).expect("whole numbers only");
    let mut object = value.as_object().expect("an object").clone();
    signing::sign(&mut object, &key(name)).expect("signed");
    Value::Object(object).to_json()
}

/// The key `new`, signed with the one before it.
fn next_key(new: u8, before: u8) -> Json {
    let public_key = b64::encode(key(new).verifying_key().as_bytes());
    let ctx = "usir:release-key-rotation:v1";
    signed(
        &json!({ "v": 1, "ctx": ctx, "public_key": public_key, "ts": NOW }),
        before,
    )
}

/// Bytes that repeat late.
fn some_bytes(count: usize) -> Vec<u8> {
    (0u32..)
        .flat_map(|n| n.wrapping_mul(2_654_435_761).to_be_bytes())
        .take(count)
        .collect()
}

/// What a connection brings of a file.
#[derive(Clone, Copy)]
enum Luck {
    /// It ends after so many bytes.
    Break(usize),
    /// There is none.
    Nothing,
}

#[derive(Default)]
struct Shelf {
    files: HashMap<String, Vec<u8>>,
    /// The website does not know what a part of a file is.
    whole_files_only: bool,
    /// What becomes of the next connections. After them all is well.
    luck: VecDeque<Luck>,
    /// The paths it was asked for, each with the part that was wanted.
    asked: Vec<String>,
    /// The names of the headers of the last request.
    headers: Vec<String>,
}

/// A website.
#[derive(Clone)]
struct Website {
    address: String,
    shelf: Arc<Mutex<Shelf>>,
}

impl Website {
    async fn open() -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").await.expect("a free port");
        let website = Self {
            address: listener.local_addr().expect("its address").to_string(),
            shelf: Arc::default(),
        };
        let this = website.clone();
        tokio::spawn(async move {
            while let Ok((stream, _)) = listener.accept().await {
                this.answer(stream).await;
            }
        });
        website
    }

    fn shelf(&self) -> MutexGuard<'_, Shelf> {
        self.shelf.lock().expect("not poisoned")
    }

    /// Answers one request. The other side may be gone at any time.
    async fn answer(&self, mut stream: TcpStream) {
        let mut head = Vec::new();
        while !head.ends_with(b"\r\n\r\n") {
            match stream.read_u8().await {
                Ok(byte) => head.push(byte),
                Err(_) => return,
            }
        }
        let (answer, only) = self.shelf().answer(&String::from_utf8(head).expect("text"));
        let _ = stream.write_all(&answer[..only.min(answer.len())]).await;
        let _ = stream.shutdown().await;
    }

    fn put(&self, path: &str, content: impl Into<Vec<u8>>) {
        self.shelf().files.insert(path.to_owned(), content.into());
    }

    fn luck(&self, luck: impl IntoIterator<Item = Luck>) {
        self.shelf().luck = luck.into_iter().collect();
    }

    /// What it was asked since the last time.
    fn asked(&self) -> Vec<String> {
        mem::take(&mut self.shelf().asked)
    }

    /// The fields of the list, unsigned: `package` is the newer version, and
    /// it is there.
    fn publish(&self, package: &[u8]) -> Json {
        self.put(PACKAGE, package);
        let sha256: String = Sha256::digest(package)
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect();
        json!({
            "v": 1,
            "ctx": "usir:android-release:v1",
            "version_code": NEW,
            "version_name": "1.2.0",
            "url": format!("https://{}{PACKAGE}", self.address),
            "sha256": sha256,
            "size": package.len(),
            "min_version_code": 3,
            "notes": { "zh-Hans": "修了几处", "en": "Several fixes" },
            "ts": NOW,
        })
    }
}

impl Shelf {
    /// What there is to say to a request, and how many bytes of that get out.
    fn answer(&mut self, head: &str) -> (Vec<u8>, usize) {
        let mut lines = head.lines();
        let path = lines
            .next()
            .and_then(|line| line.split(' ').nth(1))
            .expect("a path")
            .to_owned();
        let headers: Vec<_> = lines.filter_map(|line| line.split_once(": ")).collect();
        self.headers = headers.iter().map(|(name, _)| name.to_ascii_lowercase()).collect();
        let part = headers
            .iter()
            .find(|(name, _)| name.eq_ignore_ascii_case("range"))
            .map(|(_, part)| *part);
        self.asked.push(match part {
            Some(part) => format!("{path} {part}"),
            None => path.clone(),
        });
        let from = part.map(|part| part.strip_prefix("bytes=").and_then(|part| part.strip_suffix('-')));
        let from: Option<usize> = from.map(|from| from.expect("from a byte on").parse().expect("a number"));
        let (status, range, body) = match (self.files.get(&path), from) {
            (None, _) => ("404 Not Found", String::new(), &[][..]),
            (Some(file), None) => ("200 OK", String::new(), &file[..]),
            (Some(file), Some(_)) if self.whole_files_only => ("200 OK", String::new(), &file[..]),
            (Some(file), Some(from)) if from >= file.len() => ("416 Range Not Satisfiable", String::new(), &[][..]),
            (Some(file), Some(from)) => {
                let range = format!("content-range: bytes {from}-{}/{}\r\n", file.len() - 1, file.len());
                ("206 Partial Content", range, &file[from..])
            }
        };
        let mut answer = format!("HTTP/1.1 {status}\r\n{range}content-length: {}\r\n\r\n", body.len()).into_bytes();
        let only = match self.luck.pop_front() {
            None => usize::MAX,
            Some(Luck::Break(after)) => answer.len() + after,
            Some(Luck::Nothing) => 0,
        };
        answer.extend_from_slice(body);
        (answer, only)
    }
}

/// A phone, and the website it asks.
struct World {
    website: Website,
    clock: Arc<ManualClock>,
    data: TempDir,
    cache: TempDir,
}

impl World {
    async fn new() -> Self {
        // Another test may have been here first.
        let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();
        Self {
            website: Website::open().await,
            clock: Arc::new(ManualClock::new(Timestamp::from_millis(NOW))),
            data: TempDir::new().expect("a directory"),
            cache: TempDir::new().expect("a directory"),
        }
    }

    /// The app of the version `version_code`, just started.
    fn app(&self, version_code: u64) -> Updates {
        self.app_with_key(version_code, b'a')
    }

    fn app_with_key(&self, version_code: u64, name: u8) -> Updates {
        let site = Site {
            list: format!("http://{}{LIST}", self.website.address)
                .parse()
                .expect("an address"),
            key: key(name).verifying_key().to_bytes(),
            scheme: "http",
        };
        let installed = Installed { version_code, sdk: 29 };
        Updates::at(site, self.data.path(), self.cache.path(), installed, self.clock.clone()).expect("updates")
    }

    /// The website has a list with these fields, by the key `name`.
    fn list(&self, fields: &Json, name: u8) {
        self.website.put(LIST, signed(fields, name).to_string());
    }

    /// `updates` knows of a newer version with this package.
    async fn app_that_knows(&self, package: &[u8]) -> Updates {
        self.list(&self.website.publish(package), b'a');
        let updates = self.app(OLD);
        updates.look().await.expect("a list");
        self.website.asked();
        updates
    }

    /// Lets `work` go on, and the time pass whenever it waits for that.
    async fn pass<T>(&self, work: impl Future<Output = T>) -> T {
        let time = async {
            loop {
                self.clock.advance_to_next();
                tokio::task::yield_now().await;
            }
        };
        tokio::select! {
            done = work => done,
            never = time => never,
        }
    }

    /// The files that a package has left.
    fn files(&self) -> usize {
        fs::read_dir(self.cache.path().join("updates")).map_or(0, Iterator::count)
    }
}

/// What the app knows of a newer version.
fn newer(updates: &Updates) -> Option<Update> {
    updates.newer().borrow().clone()
}

fn version(updates: &Updates) -> Option<String> {
    newer(updates).map(|update| update.version_name)
}

/// The code of an error.
fn code<T>(result: Result<T>) -> String {
    match result {
        Ok(_) => "nothing wrong".to_owned(),
        Err(error) => error.code,
    }
}

#[tokio::test]
async fn a_newer_version_is_known_from_then_on() {
    let world = World::new().await;
    let updates = world.app(OLD);
    let mut hears = updates.newer();
    assert_eq!(*hears.borrow_and_update(), None);
    assert_eq!(world.website.asked(), [""; 0]);

    world.list(&world.website.publish(b"package"), b'a');
    updates.look_if_due().await.expect("a list");
    let update = Update {
        version_name: "1.2.0".to_owned(),
        notes: [("zh-Hans", "修了几处"), ("en", "Several fixes")]
            .map(|(l, n)| (l.to_owned(), n.to_owned()))
            .into(),
        size: 7,
        published_at: Timestamp::from_millis(NOW),
        mandatory: false,
        needs_sdk: None,
    };
    assert!(hears.has_changed().expect("open"));
    assert_eq!(*hears.borrow_and_update(), Some(update.clone()));

    // The same again is no news.
    updates.look().await.expect("a list");
    assert!(!hears.has_changed().expect("open"));

    // Also when the app starts again, without a question.
    assert_eq!(world.website.asked(), [LIST, LIST]);
    assert_eq!(newer(&world.app(OLD)), Some(update));
    // Until it is there.
    assert_eq!(newer(&world.app(NEW)), None);
    assert_eq!(world.website.asked(), [""; 0]);
}

#[tokio::test]
async fn the_website_hears_nothing_about_the_phone() {
    let world = World::new().await;
    let updates = world.app_that_knows(b"package").await;
    assert_eq!(world.website.shelf().headers, ["accept", "host"]);
    updates.download(|_| ()).await.expect("a package");
    assert_eq!(world.website.shelf().headers, ["accept", "host"]);
}

#[tokio::test]
async fn the_app_looks_once_a_day() {
    let world = World::new().await;
    let updates = world.app_that_knows(b"package").await;
    let pass = |time| world.clock.advance(time);
    pass(DAY - Duration::from_millis(1));
    updates.look_if_due().await.expect("nothing to do");
    // Another start changes nothing.
    world.app(OLD).look_if_due().await.expect("nothing to do");
    assert_eq!(world.website.asked(), [""; 0]);
    pass(Duration::from_millis(1));
    updates.look_if_due().await.expect("a list");
    assert_eq!(world.website.asked(), [LIST]);

    // Whoever wants to know gets an answer at any time.
    updates.look().await.expect("a list");
    assert_eq!(world.website.asked(), [LIST]);

    // A clock that was ahead is none to wait for.
    world.clock.set(Timestamp::from_millis(NOW));
    updates.look_if_due().await.expect("a list");
    assert_eq!(world.website.asked(), [LIST]);
}

#[tokio::test]
async fn without_an_answer_the_app_asks_again_an_hour_later() {
    let world = World::new().await;
    let updates = world.app_that_knows(b"package").await;
    world.clock.advance(DAY);
    world.website.luck([Luck::Nothing]);
    let error = updates.look_if_due().await.expect_err("no answer");
    assert_eq!(error.kind, ErrorKind::Network);
    assert!(!error.to_string().contains(&world.website.address), "{error}");
    assert_eq!(world.website.asked(), [LIST]);
    assert_eq!(version(&updates).as_deref(), Some("1.2.0"));

    world.clock.advance(HOUR - Duration::from_millis(1));
    updates.look_if_due().await.expect("nothing to do");
    assert_eq!(world.website.asked(), [""; 0]);
    world.clock.advance(Duration::from_millis(1));
    updates.look_if_due().await.expect("a list");
    assert_eq!(world.website.asked(), [LIST]);
}

#[tokio::test]
async fn only_the_project_can_offer_an_update() {
    let world = World::new().await;
    let updates = world.app(OLD);
    assert_eq!(code(updates.look().await), M_UNKNOWN);

    let list = world.website.publish(b"package");
    world.list(&list, b'x');
    assert_eq!(code(updates.look().await), codes::LIST_REFUSED);
    world.website.put(LIST, "<!doctype html>");
    assert_eq!(code(updates.look().await), codes::LIST_REFUSED);
    world.website.put(LIST, [0xff; 9]);
    assert_eq!(code(updates.look().await), codes::LIST_REFUSED);
    world.website.put(LIST, vec![b' '; 1 << 20]);
    assert_eq!(code(updates.look().await), codes::LIST_REFUSED);
    assert_eq!(newer(&updates), None);
    assert_eq!(code(updates.download(|_| ()).await), NOT_FOUND);

    world.list(&list, b'a');
    updates.look().await.expect("a list");
    assert_eq!(version(&updates).as_deref(), Some("1.2.0"));
}

#[tokio::test]
async fn an_older_list_takes_nothing_back() {
    let world = World::new().await;
    let updates = world.app_that_knows(b"package").await;
    let mut list = world.website.publish(b"package");
    list["version_code"] = json!(10);
    list["ts"] = json!(NOW - 1);
    world.list(&list, b'a');
    updates.look().await.expect("a list");
    assert_eq!(version(&updates).as_deref(), Some("1.2.0"));

    // The project can.
    list["ts"] = json!(NOW + 1000);
    world.list(&list, b'a');
    updates.look().await.expect("a list");
    assert_eq!(version(&updates), None);

    // That one is dated ahead, and does not stand in the way.
    world.list(&world.website.publish(b"package"), b'a');
    updates.look().await.expect("a list");
    assert_eq!(version(&updates).as_deref(), Some("1.2.0"));
}

#[tokio::test]
async fn a_new_release_key_takes_the_place_of_the_old_one() {
    let world = World::new().await;
    let updates = world.app(OLD);
    let old = world.website.publish(b"package");
    let mut new = old.clone();
    new["next_keys"] = json!([next_key(b'b', b'a')]);
    world.list(&new, b'b');
    updates.look().await.expect("a list");
    assert_eq!(version(&updates).as_deref(), Some("1.2.0"));

    // Whoever still has the old key cannot do anything with it.
    for app in [&updates, &world.app(OLD)] {
        world.list(&old, b'a');
        assert_eq!(code(app.look().await), codes::LIST_REFUSED);
        world.list(&new, b'b');
        app.look().await.expect("a list");
    }

    // An app with another key goes by that one.
    let updates = world.app_with_key(OLD, b'c');
    assert_eq!(newer(&updates), None);
    assert_eq!(code(updates.look().await), codes::LIST_REFUSED);
    world.list(&old, b'c');
    updates.look_if_due().await.expect("nothing to do, it has just failed");
    updates.look().await.expect("a list");
    assert_eq!(version(&updates).as_deref(), Some("1.2.0"));
}

#[tokio::test]
async fn some_updates_must_be_and_some_cannot() {
    let world = World::new().await;
    let mut list = world.website.publish(b"package");
    list["min_version_code"] = json!(OLD);
    list["min_sdk"] = json!(29);
    world.list(&list, b'a');
    let updates = world.app(OLD);
    updates.look().await.expect("a list");
    let update = newer(&updates).expect("an update");
    assert_eq!((update.mandatory, update.needs_sdk), (false, None));

    list["min_version_code"] = json!(OLD + 1);
    list["min_sdk"] = json!(30);
    world.list(&list, b'a');
    updates.look().await.expect("a list");
    let update = newer(&updates).expect("an update");
    assert_eq!((update.mandatory, update.needs_sdk), (true, Some(30)));
    // There is no use in bringing it.
    world.website.asked();
    assert_eq!(code(updates.download(|_| ()).await), NOT_FOUND);
    assert_eq!(world.website.asked(), [""; 0]);
}

#[tokio::test]
async fn brings_the_package_once() {
    let world = World::new().await;
    let package = some_bytes(3_000_000);
    let updates = world.app_that_knows(&package).await;
    assert_eq!(code(updates.package().await), NOT_FOUND);

    let heard = Mutex::new(Vec::new());
    updates
        .download(|bytes| heard.lock().unwrap().push(bytes))
        .await
        .expect("a package");
    let heard = heard.into_inner().unwrap();
    assert_eq!((heard.first(), heard.last()), (Some(&0), Some(&3_000_000)));
    assert!(heard.is_sorted() && heard.len() > 4, "{heard:?}");
    assert_eq!(world.website.asked(), [PACKAGE]);

    // Also when the app starts again.
    for app in [&updates, &world.app(OLD)] {
        app.download(|bytes| assert_eq!(bytes, 3_000_000))
            .await
            .expect("a package");
        let path = app.package().await.expect("a package");
        assert_eq!(path.extension().and_then(|end| end.to_str()), Some("apk"));
        assert!(fs::read(path).unwrap() == package);
    }
    assert_eq!(world.website.asked(), [""; 0]);
    assert_eq!(world.files(), 1);

    // Once it is installed nobody needs it.
    world.app(NEW);
    assert_eq!(world.files(), 0);
}

#[tokio::test]
async fn goes_on_after_a_lost_connection() {
    let world = World::new().await;
    let package = some_bytes(2_000_000);
    let updates = world.app_that_knows(&package).await;
    world.website.luck([
        Luck::Break(700_000),
        Luck::Nothing,
        Luck::Nothing,
        Luck::Nothing,
        Luck::Break(1),
        Luck::Nothing,
        Luck::Nothing,
        Luck::Nothing,
    ]);
    world.pass(updates.download(|_| ())).await.expect("a package");
    assert!(fs::read(updates.package().await.expect("a package")).unwrap() == package);
    let asked = world.website.asked();
    assert_eq!(asked.len(), 9);
    assert_eq!(asked[0], PACKAGE);
    assert_eq!(asked[1], format!("{PACKAGE} bytes=700000-"));
    assert_eq!(asked[8], format!("{PACKAGE} bytes=700001-"));
}

#[tokio::test]
async fn gives_up_and_goes_on_when_somebody_asks_again() {
    let world = World::new().await;
    let package = some_bytes(2_000_000);
    let updates = world.app_that_knows(&package).await;
    world
        .website
        .luck([Luck::Break(1_500_000)].into_iter().chain([Luck::Nothing; 4]));
    let error = world.pass(updates.download(|_| ())).await.expect_err("no connection");
    assert_eq!(error.kind, ErrorKind::Network);
    assert!(!error.to_string().contains(&world.website.address), "{error}");
    assert_eq!(world.clock.now(), Timestamp::from_millis(NOW + 51_000));
    assert_eq!(world.website.asked().len(), 5);

    // Also when the app starts again.
    let updates = world.app(OLD);
    updates
        .download(|bytes| assert!(bytes >= 1_500_000))
        .await
        .expect("a package");
    assert_eq!(world.website.asked(), [format!("{PACKAGE} bytes=1500000-")]);
    assert!(fs::read(updates.package().await.expect("a package")).unwrap() == package);
}

#[tokio::test]
async fn a_website_that_knows_no_parts_starts_again() {
    let world = World::new().await;
    let package = some_bytes(2_000_000);
    let updates = world.app_that_knows(&package).await;
    world.website.shelf().whole_files_only = true;
    world.website.luck([Luck::Break(700_000), Luck::Break(600_000)]);
    world.pass(updates.download(|_| ())).await.expect("a package");
    assert!(fs::read(updates.package().await.expect("a package")).unwrap() == package);

    // Not for ever, if it never comes to the end.
    let updates = world.app_that_knows(&some_bytes(2_000_001)).await;
    world.website.luck([Luck::Break(700_000); 99]);
    let error = world.pass(updates.download(|_| ())).await.expect_err("never whole");
    assert_eq!(error.kind, ErrorKind::Network);
    assert_eq!(world.website.asked().len(), 5);
}

#[tokio::test]
async fn takes_no_other_package() {
    let world = World::new().await;
    let package = some_bytes(700_000);
    let updates = world.app_that_knows(&package).await;
    let mut wrong = package.clone();
    wrong[699_999] ^= 1;
    let longer = [&package[..], b"."].concat();
    for other in [&wrong, &longer] {
        world.website.put(PACKAGE, &other[..]);
        assert_eq!(code(updates.download(|_| ()).await), codes::PACKAGE_REFUSED);
        assert_eq!(world.files(), 0);
        assert_eq!(code(updates.package().await), NOT_FOUND);
    }

    // What ends too early might only have lost its connection.
    world.website.put(PACKAGE, &package[..600_000]);
    world.website.asked();
    assert_eq!(code(world.pass(updates.download(|_| ())).await), codes::PACKAGE_REFUSED);
    assert_eq!(
        world.website.asked(),
        [PACKAGE.to_owned(), format!("{PACKAGE} bytes=600000-")]
    );
    assert_eq!(world.files(), 0);

    world.website.shelf().files.clear();
    assert_eq!(code(updates.download(|_| ()).await), M_UNKNOWN);
    world.website.put(PACKAGE, package);
    updates.download(|_| ()).await.expect("the package");
    updates.package().await.expect("the package");
}

#[tokio::test]
async fn a_package_that_somebody_has_changed_is_none() {
    let world = World::new().await;
    let updates = world.app_that_knows(b"package").await;
    updates.download(|_| ()).await.expect("a package");
    let path = updates.package().await.expect("a package");
    fs::write(&path, b"packagf").unwrap();
    assert_eq!(code(updates.package().await), NOT_FOUND);
    assert!(!path.exists());
    updates.download(|_| ()).await.expect("a package");
    assert_eq!(updates.package().await.expect("a package"), path);
}

#[tokio::test]
async fn whoever_gives_up_disturbs_nobody() {
    let world = World::new().await;
    let package = some_bytes(3_000_000);
    let updates = world.app_that_knows(&package).await;
    for enough in [1, 600_000, 1_200_000] {
        let (stop, stopped) = tokio::sync::oneshot::channel::<()>();
        let stop = Mutex::new(Some(stop));
        let download = updates.download(|bytes| {
            if bytes >= enough {
                stop.lock().unwrap().take();
            }
        });
        tokio::select! {
            biased;
            _ = stopped => {}
            _ = download => panic!("nobody has given up"),
        }
    }
    let (first, second) = tokio::join!(updates.download(|_| ()), updates.download(|_| ()));
    first.expect("a package");
    second.expect("a package");
    assert!(fs::read(updates.package().await.expect("a package")).unwrap() == package);
}

#[tokio::test]
async fn a_full_phone_brings_nothing() {
    let world = World::new().await;
    let mut list = world.website.publish(b"package");
    list["size"] = json!(1u64 << 52);
    world.list(&list, b'a');
    let updates = world.app(OLD);
    updates.look().await.expect("a list");
    world.website.asked();
    let error = updates.download(|_| ()).await.expect_err("no space");
    assert_eq!(error.kind, ErrorKind::Conflict);
    assert_eq!(error.code, usir_types::archive::codes::STORAGE_FULL);
    assert_eq!(world.website.asked(), [""; 0]);
}

#[test]
fn the_app_knows_where_to_ask() {
    let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();
    let dir = TempDir::new().unwrap();
    let installed = Installed {
        version_code: 1,
        sdk: 24,
    };
    let clock = Arc::new(ManualClock::default());
    let updates = Updates::open(dir.path(), dir.path(), installed, clock).expect("updates");
    assert_eq!(
        updates.site.list.as_str(),
        format!("https://{WEBSITE_DOMAIN}/android/release.json")
    );
    assert_eq!(updates.site.scheme, "https");
    assert!(signing::verifying_key(&updates.site.key).is_some());
}
