// SPDX-License-Identifier: AGPL-3.0-only

//! [`Announced`]: the messages that notifications told the user of before the
//! app got them. And [`Told`], with which the app forgets them.

use std::fs::{self, File};
use std::io;
use std::path::{Path, PathBuf};

use sha2::{Digest, Sha256};
use tokio::sync::watch;
use usir_types::{Archive, EventId, Result, RoomId};

use super::quiet::{Quiet, QuietRooms};
use crate::disk::blocking;

/// The directory, beside the archive.
const DIR: &str = "announced";

/// A server can tell of any number of messages. More are not counted.
const MOST: usize = 1000;

/// How many letters stand for a room, or for an event.
const TAG_LEN: usize = 32;

/// What stands between the two for a message that the icon counts: one that
/// mentions the user, or any other.
const COUNTS: [char; 2] = ['@', '-'];

/// The same in a room that the user has muted.
const DOES_NOT_COUNT: [char; 2] = ['~', '='];

/// The messages that notifications told the user of and the archive does not
/// have yet. The number on the app's icon counts them as well.
///
/// Whoever shows a notification only reads the archive, and on an iPhone it is
/// another process than the app. So each message is an empty file of its own,
/// which can be added at any time. Its name says which one it is, so that a
/// message of which the server tells twice counts once, but only to whoever has
/// the key: the names of rooms and events stay out of it.
#[derive(Clone, Debug)]
pub struct Announced {
    dir: PathBuf,
}

/// A message that a notification is about.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Announcement(String);

impl Announcement {
    /// The one that is `event` in `room`. `mentions_me`: it mentions the user,
    /// who has a notification of its own for that. `quiet`: what the user does
    /// not want to hear of there. `key` is a secret of this login.
    pub fn new(key: &[u8; 32], room: &RoomId, event: &EventId, mentions_me: bool, quiet: Option<Quiet>) -> Self {
        let tag = |of: &str| {
            let hash = Sha256::new()
                .chain_update(key)
                .chain_update("usir:announced:v1")
                .chain_update(of)
                .finalize();
            let hex = hash.iter().take(TAG_LEN / 2).map(|byte| format!("{byte:02x}"));
            hex.collect::<String>()
        };
        let [mention, other] = if quiet.is_some() { DOES_NOT_COUNT } else { COUNTS };
        let kind = if mentions_me { mention } else { other };
        Self(format!("{}{kind}{}", tag(room.as_str()), tag(event.as_str())))
    }

    /// The name of a file, if it is one of ours.
    fn parse(name: &str) -> Option<Self> {
        let (room, rest) = name.split_at_checked(TAG_LEN)?;
        let event = rest.strip_prefix(|kind| COUNTS.contains(&kind) || DOES_NOT_COUNT.contains(&kind))?;
        let is_tag = |tag: &str| tag.len() == TAG_LEN && tag.bytes().all(|b| b.is_ascii_hexdigit());
        (is_tag(room) && is_tag(event)).then(|| Self(name.to_owned()))
    }

    /// Whether the icon counts it.
    fn counts(&self) -> bool {
        self.0.get(TAG_LEN..).is_some_and(|rest| rest.starts_with(COUNTS))
    }

    /// Whether both are in the same room, and both mention the user or neither
    /// does.
    fn is_like(&self, other: &Self) -> bool {
        self.0.as_bytes().get(..=TAG_LEN) == other.0.as_bytes().get(..=TAG_LEN)
    }

    /// Whether both are the same event. When the first notification of it came,
    /// nobody may have been able to tell whom it mentions.
    fn is_same(&self, other: &Self) -> bool {
        self.0.as_bytes().get(TAG_LEN + 1..) == other.0.as_bytes().get(TAG_LEN + 1..)
    }
}

impl Announced {
    /// Those of the account whose archive is in `archive`.
    pub fn beside(archive: &Path) -> Self {
        Self { dir: archive.join(DIR) }
    }

    /// Adds `message`, unless it is there already.
    pub async fn add(&self, message: &Announcement) -> Result<()> {
        let (all, message) = (self.clone(), message.clone());
        blocking("note an announcement", move || {
            let there = all.read()?;
            if there.len() >= MOST || there.iter().any(|other| other.is_same(&message)) {
                return Ok(());
            }
            // The archive's directory is there, or there is nothing to count.
            match fs::create_dir(&all.dir) {
                Err(e) if e.kind() != io::ErrorKind::AlreadyExists => return Err(e),
                _ => {}
            }
            File::create(all.dir.join(message.0)).map(drop)
        })
        .await
    }

    /// The number on the app's icon: the unread messages of `archive`, beside
    /// which these are, and these. Those of private chats and communities that
    /// the user has muted are not in it, as on the pages of the app.
    pub async fn badge(&self, archive: &dyn Archive) -> Result<u32> {
        let quiet = QuietRooms::read(archive).await?.unread(archive).await?;
        let unread = archive.total_unread().await?.saturating_sub(quiet);
        let announced = self.count_if(Announcement::counts).await?;
        Ok(u32::try_from(unread).unwrap_or(u32::MAX).saturating_add(announced))
    }

    /// How many of them are for the same notification as `message`: those of
    /// its room that mention the user, or those that do not.
    pub async fn count_like(&self, message: &Announcement) -> Result<u32> {
        let message = message.clone();
        self.count_if(move |other| other.is_like(&message)).await
    }

    /// Whether there are none, so that the archive has every message that
    /// notifications told of.
    pub(super) async fn is_empty(&self) -> Result<bool> {
        Ok(self.count_if(|_| true).await? == 0)
    }

    async fn count_if(&self, counts: impl Fn(&Announcement) -> bool + Send + 'static) -> Result<u32> {
        let all = self.clone();
        blocking("count the announcements", move || {
            let count = all.read()?.iter().filter(|message| counts(message)).count();
            Ok(u32::try_from(count).unwrap_or(u32::MAX))
        })
        .await
    }

    /// Forgets `these`. Returns whether any of them were there.
    async fn forget(&self, these: Vec<Announcement>) -> Result<bool> {
        let all = self.clone();
        blocking("forget announcements", move || {
            let mut were_there = false;
            for message in these {
                match fs::remove_file(all.dir.join(message.0)) {
                    Err(e) if e.kind() == io::ErrorKind::NotFound => {}
                    removed => {
                        removed?;
                        were_there = true;
                    }
                }
            }
            Ok(were_there)
        })
        .await
    }

    fn read(&self) -> io::Result<Vec<Announcement>> {
        let entries = match fs::read_dir(&self.dir) {
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
            entries => entries?,
        };
        let mut there = Vec::new();
        for entry in entries {
            there.extend(entry?.file_name().to_str().and_then(Announcement::parse));
        }
        Ok(there)
    }
}

/// What notifications told of, for the app: it forgets those that the archive
/// has, or that are not going to come any more.
#[derive(Clone)]
pub(super) struct Told {
    announced: Announced,
    /// How many times it has forgotten some.
    times: watch::Sender<u64>,
}

impl Told {
    /// Those of the account whose archive is in `archive`.
    pub(super) fn beside(archive: &Path, times: &watch::Sender<u64>) -> Self {
        Self {
            announced: Announced::beside(archive),
            times: times.clone(),
        }
    }

    /// Those that are there now.
    pub(super) async fn now(&self) -> Vec<Announcement> {
        let all = self.announced.clone();
        let there = blocking("look for announcements", move || all.read()).await;
        // The next look may do.
        there.unwrap_or_default()
    }

    /// Forgets `these`, and says so.
    pub(super) async fn forget(&self, these: Vec<Announcement>) {
        if these.is_empty() {
            return;
        }
        // The next time makes up for a failure: they are still there then.
        if self.announced.forget(these).await.unwrap_or(true) {
            self.times.send_modify(|times| *times += 1);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const KEY: [u8; 32] = [7; 32];

    fn message(room: &str, event: &str, mentions_me: bool) -> Announcement {
        Announcement::new(&KEY, &room.into(), &event.into(), mentions_me, None)
    }

    #[tokio::test]
    async fn each_message_counts_once_until_they_are_forgotten() {
        let dir = tempfile::tempdir().unwrap();
        let announced = Announced::beside(dir.path());
        assert_eq!(announced.count_if(|_| true).await.unwrap(), 0);

        let one = message("!garden", "$one", false);
        let (two, to_me) = (message("!garden", "$two", false), message("!garden", "$three", true));
        let elsewhere = message("!chat", "$four", false);
        let again = message("!garden", "$one", true);
        for message in [&one, &two, &to_me, &elsewhere, &one, &again] {
            announced.add(message).await.unwrap();
        }
        // Something that others left there.
        for name in ["", ".DS_Store", "\u{e9}".repeat(40).as_str()] {
            let _ = File::create(dir.path().join(DIR).join(name));
        }
        assert_eq!(announced.count_if(|_| true).await.unwrap(), 4);
        assert_eq!(announced.count_like(&one).await.unwrap(), 2);
        assert_eq!(announced.count_like(&to_me).await.unwrap(), 1);
        // Also for one that is not there.
        assert_eq!(announced.count_like(&message("!chat", "$new", false)).await.unwrap(), 1);
        assert_eq!(announced.count_like(&message("!chat", "$new", true)).await.unwrap(), 0);

        let times = watch::Sender::default();
        let told = Told::beside(dir.path(), &times);
        let there = told.now().await;
        // One more comes meanwhile.
        let new = message("!chat", "$new", false);
        announced.add(&new).await.unwrap();
        told.forget(there.clone()).await;
        assert_eq!((told.now().await, *times.borrow()), (vec![new], 1));
        told.forget(there).await;
        told.forget(Vec::new()).await;
        assert_eq!(*times.borrow(), 1);
    }

    #[tokio::test]
    async fn the_icon_does_not_count_what_is_muted() {
        let dir = tempfile::tempdir().unwrap();
        let announced = Announced::beside(dir.path());
        let mut all = Vec::new();
        for (event, quiet) in [
            ("$one", None),
            ("$two", Some(Quiet::ButMentions)),
            ("$three", Some(Quiet::All)),
        ] {
            for (mentions_me, event) in [(false, event.to_owned()), (true, format!("{event}_me"))] {
                let message = Announcement::new(&KEY, &"!garden".into(), &event.into(), mentions_me, quiet);
                announced.add(&message).await.unwrap();
                all.push(announced.count_like(&message).await.unwrap());
            }
        }
        assert_eq!(all, [1, 1, 1, 1, 2, 2]);
        assert_eq!(announced.count_if(|_| true).await.unwrap(), 6);
        assert_eq!(announced.count_if(Announcement::counts).await.unwrap(), 2);
    }

    #[tokio::test]
    async fn no_server_fills_the_phone() {
        let dir = tempfile::tempdir().unwrap();
        let announced = Announced::beside(dir.path());
        fs::create_dir(&announced.dir).unwrap();
        for number in 0..MOST {
            let Announcement(name) = message("!garden", &format!("${number}"), false);
            File::create(announced.dir.join(name)).unwrap();
        }
        announced.add(&message("!garden", "$new", false)).await.unwrap();
        assert_eq!(announced.count_if(|_| true).await.unwrap(), 1000);
    }

    #[tokio::test]
    async fn what_has_no_archive_is_not_counted() {
        let dir = tempfile::tempdir().unwrap();
        let announced = Announced::beside(&dir.path().join("gone"));
        announced.add(&message("!garden", "$one", false)).await.unwrap_err();
        assert_eq!(announced.count_if(|_| true).await.unwrap(), 0);
    }

    #[test]
    fn a_name_says_nothing_without_the_key() {
        let ours = message("!garden", "$one", false);
        assert_eq!(Announcement::parse(&ours.0), Some(ours.clone()));
        let guessed = Announcement::new(&[8; 32], &"!garden".into(), &"$one".into(), false, None);
        let tags = |message: &Announcement| {
            let (room, event) = message.0.split_once('-').unwrap();
            [room.to_owned(), event.to_owned()]
        };
        let (ours, guessed) = (tags(&ours), tags(&guessed));
        assert!(ours.iter().all(|tag| !guessed.contains(tag)));
    }
}
