// SPDX-License-Identifier: AGPL-3.0-only

//! The new phone's side: it shows the QR code, finds out whether whoever
//! connects is the old phone, and takes in what that sends.

use std::fmt;
use std::sync::Arc;
use std::time::Duration;

use futures::future::{Either, select};
use usir_types::archive::ModuleImport;
use usir_types::clock::timeout;
use usir_types::matrix::DeviceTarget;
use usir_types::transport::{LocalChannel, LocalConnector, codes as transport_codes};
use usir_types::{ErrorKind, Result, UsirError};

use super::frame::{Frame, MAX_NAMES, StopReason};
use super::hello::{COMMIT_BYTES, HANDSHAKE_BYTES, Role};
use super::line::{Ended, Line};
use super::{
    ANSWER_LIMIT, HELLO_LIMIT, Halt, MAX_FILES_THERE, Migration, Page, Rest, State, digits, end, not_nearby, refused,
};
use crate::backup::codes as backup_codes;
use crate::backup::files::OwnFiles;
use crate::backup::import::{Import, Imported};
use crate::links::{MigrationCode, Site};
use crate::provider::DeviceIdentity;

/// How long a QR code is good for.
const CODE_LIFE: Duration = Duration::from_secs(120);
/// After so many QR codes that somebody else used up, it ends.
const MAX_SPOILED: u32 = 3;
/// How long it waits for the old phone to hear that everything is here.
const DONE_LIMIT: Duration = Duration::from_secs(10);
/// How many bytes it takes in before it says so again.
const TAKEN_EVERY: u64 = 256 * 1024;

/// Proof that the phone at the other end is the old phone of the account that
/// is logged in here: only this module makes one, once it knows.
pub(crate) struct Recognized(());

/// The new phone. The account is logged in on it, its first sync is over, and
/// it is taking the account over.
pub struct NewPhone {
    /// Waits on the local network.
    pub connector: Arc<dyn LocalConnector>,
    /// The provider of this device.
    pub identity: Arc<DeviceIdentity>,
    /// Takes in what belongs to the direct chats, while nothing else of that
    /// module runs.
    pub direct_chats: Arc<dyn ModuleImport>,
    /// Everything else: it has stopped before anything comes in, and goes on
    /// with that.
    pub rest: Arc<dyn Rest>,
    /// How links are written.
    pub site: Site<'static>,
}

impl fmt::Debug for NewPhone {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("NewPhone")
    }
}

/// What became of a QR code.
enum Shown {
    /// Somebody who saw it has connected.
    Used(LocalChannel),
    /// Nobody came in time.
    Expired,
    /// Somebody spoiled it who has not seen it.
    Spoiled,
}

impl NewPhone {
    /// Shows a QR code, and takes in everything from the old phone that scans
    /// it, on the tokio runtime that this is called on. What came over so far
    /// stays when it ends before: the next time takes only what is missing.
    ///
    /// Ends with
    /// [`NOT_NEARBY`](super::codes::NOT_NEARBY) when this phone is on no
    /// local network, with [`REFUSED`](super::codes::REFUSED) after three QR
    /// codes that somebody else used up or three times wrong digits, and with
    /// [`INTERRUPTED`](super::codes::INTERRUPTED) when it breaks off.
    pub fn receive(self) -> Migration {
        Migration::start(None, self.rest.clone(), |page, halt| async move {
            self.run(&page, &halt).await
        })
    }

    async fn run(self, page: &Page, halt: &Halt) -> Result<Imported> {
        let me = self.identity.this_device()?;
        for _ in 0..MAX_SPOILED {
            let channel = loop {
                match self.show_code(&me, page, halt).await {
                    Ok(Shown::Used(channel)) => break Some(channel),
                    Ok(Shown::Expired) => {}
                    Ok(Shown::Spoiled) => break None,
                    Err(ended) => return Err(ended.into_error(Role::New)),
                }
            };
            let Some(LocalChannel {
                transport,
                handshake_hash,
            }) = channel
            else {
                continue;
            };
            page.show(State::Connecting);
            let line = Line::new(transport, self.identity.clock().clone());
            let commit = match halt.or(self.meet(&line, &me, &handshake_hash)).await.flatten() {
                Ok(commit) => commit,
                Err(ended) => {
                    let of_this_phone = matches!(&ended, Ended::Here { tell, .. } if *tell != StopReason::NotOwn);
                    let error = end(line, ended, Role::New).await;
                    if of_this_phone {
                        return Err(error);
                    }
                    continue;
                }
            };
            let mut stopped = false;
            let taking = self.take(&line, &handshake_hash, commit, page, &mut stopped);
            let taken = halt.or(taking).await.flatten();
            page.stop_asking();
            if stopped {
                self.rest.go_on().await;
            }
            return match taken {
                Ok(imported) => match line.finish(Some(Frame::Done(imported)), DONE_LIMIT).await {
                    None => Ok(imported),
                    // It stopped before it heard that, and goes on as it was.
                    Some(reason) => Err(Ended::Stopped(reason).into_error(Role::New)),
                },
                Err(ended) => Err(end(line, ended, Role::New).await),
            };
        }
        Err(refused("somebody else connects in place of the old phone"))
    }

    /// Shows a QR code until somebody uses it, or it is too old.
    async fn show_code(&self, me: &DeviceTarget, page: &Page, halt: &Halt) -> Result<Shown, Ended> {
        let listening = halt.or(self.connector.listen(me.clone())).await?;
        let listening = listening.map_err(not_nearby)?;
        let code = MigrationCode::of_invite(me, &listening.invite())
            .map_err(|error| UsirError::internal(format!("no QR code for this phone: {error}")))?;
        let clock = self.identity.clock();
        page.show(State::ShowCode {
            link: self.site.migration_link(&code),
            device_id: me.device_id.clone(),
            expires: clock.now().saturating_add(CODE_LIFE),
        });
        let waited = halt.or(timeout(&**clock, CODE_LIFE, listening.accepted())).await;
        // The code goes with the page. Somebody may have connected just now.
        listening.cancel().await;
        let accepted = listening.accepted().await;
        if let Err(ended) = waited {
            if let Ok(channel) = accepted {
                channel.transport.close().await;
            }
            return Err(ended);
        }
        match accepted {
            Ok(channel) => Ok(Shown::Used(channel)),
            Err(error) if error.kind == ErrorKind::Cancelled => Ok(Shown::Expired),
            Err(error) if error.code == transport_codes::CONNECT_FAILED => Ok(Shown::Spoiled),
            Err(error) => Err(error.into()),
        }
    }

    /// Both phones say who they are. Gives what the old one is bound to for
    /// the digits, for an account that needs them.
    async fn meet(
        &self,
        line: &Line,
        me: &DeviceTarget,
        handshake: &[u8; HANDSHAKE_BYTES],
    ) -> Result<Option<[u8; COMMIT_BYTES]>, Ended> {
        let hello = self.identity.sign_hello(Role::New, handshake, None).await?;
        line.send(&Frame::Hello(hello)).await?;
        let Frame::Hello(hello) = line.receive_within(HELLO_LIMIT).await? else {
            return Err(Ended::Wrong("no hello"));
        };
        let checked = self.identity.check_old_phone(&hello, &me.device_id, handshake).await?;
        checked.map_err(|why| not_the_old_phone(&format!("its hello: {why}")))
    }

    /// Takes in what the old phone sends, once this one knows it for sure.
    /// `stopped` tells whether the rest of this phone has to go on after it.
    async fn take(
        &self,
        line: &Line,
        handshake: &[u8; HANDSHAKE_BYTES],
        commit: Option<[u8; COMMIT_BYTES]>,
        page: &Page,
        stopped: &mut bool,
    ) -> Result<Imported, Ended> {
        if let Some(commit) = commit {
            self.compare_digits(line, handshake, &commit, page).await?;
            page.show(State::Connecting);
        }
        let old_phone = Recognized(());
        // Before the old phone does: what others send while neither of them
        // listens is lost to both.
        *stopped = true;
        self.rest.stop().await?;
        self.tell_files(line).await?;
        line.send(&Frame::Ready).await?;
        // It looks for what is missing here first. That takes as long as it has
        // files, and it says that it is still there.
        let Frame::Start { about_bytes } = line.receive().await? else {
            return Err(Ended::Wrong("no start"));
        };
        let (mut messages_from, mut files_from) = (u64::MAX, u64::MAX);
        page.show(State::under_way(0, messages_from, files_from, about_bytes));
        let mut import = Import::from_old_phone(self.identity.clone(), self.direct_chats.clone(), old_phone);
        let (mut taken, mut told) = (0, 0);
        let (left_out, skipped) = loop {
            match line.receive().await? {
                Frame::Data(bytes) => {
                    import.push(&bytes).await.map_err(not_taken)?;
                    if import.has_keys() {
                        messages_from = messages_from.min(taken);
                    }
                    if import.has_messages() {
                        files_from = files_from.min(taken);
                    }
                    taken += bytes.len() as u64;
                    if taken - told >= TAKEN_EVERY {
                        told = taken;
                        line.send(&Frame::Taken(taken)).await?;
                        page.show(State::under_way(taken, messages_from, files_from, about_bytes));
                    }
                }
                Frame::End { left_out, skipped } => break (left_out, skipped),
                _ => return Err(Ended::Wrong("something else than the backup")),
            }
        };
        let mut imported = import.end().await.map_err(not_taken)?;
        imported.left_out = imported.left_out.saturating_add(left_out);
        imported.files = imported.files.saturating_add(skipped);
        Ok(imported)
    }

    /// Says which files are here already, from the last time that it broke
    /// off or from a server: the old phone does not send these.
    async fn tell_files(&self, line: &Line) -> Result<(), Ended> {
        let mut files = OwnFiles::of(self.identity.archive().clone());
        let mut names = Vec::new();
        for _ in 0..MAX_FILES_THERE {
            let Some(file) = files.next().await? else {
                break;
            };
            names.push(file.name());
            if names.len() == MAX_NAMES {
                line.send(&Frame::Have(std::mem::take(&mut names))).await?;
            }
        }
        if names.is_empty() {
            return Ok(());
        }
        line.send(&Frame::Have(names)).await
    }

    /// Has the user type the digits that the old phone shows. Nobody else
    /// can know them.
    async fn compare_digits(
        &self,
        line: &Line,
        handshake: &[u8; HANDSHAKE_BYTES],
        commit: &[u8; COMMIT_BYTES],
        page: &Page,
    ) -> Result<(), Ended> {
        let nonce = self.identity.random();
        line.send(&Frame::Nonce(nonce)).await?;
        let Frame::Nonce(of_old) = line.receive_within(ANSWER_LIMIT).await? else {
            return Err(Ended::Wrong("no number for the digits"));
        };
        if digits::commitment(handshake, &of_old) != *commit {
            return Err(not_the_old_phone("another number than it was bound to"));
        }
        let answer = page.ask(digits::digits(handshake, &of_old, &nonce));
        let meanwhile = std::pin::pin!(line.receive());
        match select(answer, meanwhile).await {
            Either::Left((Ok(true), _)) => Ok(()),
            Either::Left((_, _)) => Err(Ended::Here {
                tell: StopReason::WrongDigits,
                error: refused("wrong digits three times"),
            }),
            Either::Right((Ok(_), _)) => Err(Ended::Wrong("a frame while the user types")),
            Either::Right((Err(ended), _)) => Err(ended),
        }
    }
}

fn not_the_old_phone(why: &str) -> Ended {
    Ended::Here {
        tell: StopReason::NotOwn,
        error: refused(&format!("the phone at the other end is not the old phone: {why}")),
    }
}

/// What it is when a part of the backup is not taken in.
fn not_taken(error: UsirError) -> Ended {
    match error.code.as_str() {
        backup_codes::NOT_OWN => not_the_old_phone("the backup of another account"),
        // No file that the user could get once more.
        backup_codes::DAMAGED | backup_codes::MALFORMED => Ended::Wrong("a backup that cannot be read"),
        _ => error.into(),
    }
}
