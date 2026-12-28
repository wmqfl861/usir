// SPDX-License-Identifier: AGPL-3.0-only

//! The old phone's side: it connects to the phone whose QR code it scanned,
//! finds out whether that is the account's new phone, and sends everything.

use std::collections::HashSet;
use std::fmt;
use std::pin::pin;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use futures::FutureExt as _;
use futures::future::{Either, select};
use usir_types::transport::LocalConnector;
use usir_types::{DeviceId, Result};
use zeroize::Zeroizing;

use super::frame::{Frame, MAX_DATA_BYTES, StopReason};
use super::hello::{HANDSHAKE_BYTES, Role};
use super::line::{Ended, Line};
use super::{
    ANSWER_LIMIT, HELLO_LIMIT, Halt, MAX_FILES_THERE, Migration, Page, Rest, State, digits, end, not_nearby,
    other_phone,
};
use crate::backup::body::BackupWriter;
use crate::backup::export::Export;
use crate::backup::files::{self, FileName};
use crate::backup::import::Imported;
use crate::links::MigrationCode;
use crate::provider::DeviceIdentity;

/// The old phone. The user has agreed to send everything to the phone whose
/// QR code it scanned, and the server says that this is the phone that is
/// taking the account over.
pub struct OldPhone {
    /// Connects on the local network.
    pub connector: Arc<dyn LocalConnector>,
    /// The provider of this device.
    pub identity: Arc<DeviceIdentity>,
    /// Everything else. It goes on when not everything went to the new phone.
    /// Otherwise it hears nothing more, and must not go on as long as the new
    /// phone has the account, or is about to: this one would take in what that
    /// one never gets.
    pub rest: Arc<dyn Rest>,
}

impl fmt::Debug for OldPhone {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("OldPhone")
    }
}

impl OldPhone {
    /// Sends everything to the phone that shows `code`, on the tokio runtime
    /// that this is called on. When it ends before, this phone goes on as it
    /// was. Once the new phone has everything, this one sends no more
    /// messages: the new one completes the takeover, and this one is logged
    /// out.
    ///
    /// Ends with
    /// [`OTHER_PHONE`](super::codes::OTHER_PHONE) when the phone at the other
    /// end is not the account's new one, with
    /// [`NOT_NEARBY`](super::codes::NOT_NEARBY) when there is no way to it,
    /// with [`REFUSED`](super::codes::REFUSED) when the user typed wrong
    /// digits three times, and with
    /// [`INTERRUPTED`](super::codes::INTERRUPTED) when it breaks off.
    pub fn send(self, code: MigrationCode) -> Migration {
        Migration::start(Some(State::Connecting), self.rest.clone(), |page, halt| async move {
            self.run(&code, &page, &halt).await
        })
    }

    async fn run(self, code: &MigrationCode, page: &Page, halt: &Halt) -> Result<Imported> {
        let (new_phone, invite) = code.to_invite();
        if new_phone.user_id != self.identity.this_device()?.user_id {
            return Err(other_phone());
        }
        let dialed = halt.or(self.connector.dial(new_phone.clone(), &invite)).await;
        let channel = dialed
            .map_err(|ended| ended.into_error(Role::Old))?
            .map_err(not_nearby)?;
        let line = Line::new(channel.transport, self.identity.clock().clone());
        let mut stopped = false;
        let giving = self.give(&line, &new_phone.device_id, &channel.handshake_hash, page, &mut stopped);
        match halt.or(giving).await.flatten() {
            Ok(imported) => {
                // The new phone has said all: closing tells it that this one
                // knows.
                line.finish(None, super::STOP_LIMIT).await;
                Ok(imported)
            }
            Err(ended) => {
                let error = end(line, ended, Role::Old).await;
                if stopped {
                    self.rest.go_on().await;
                }
                Err(error)
            }
        }
    }

    /// Sends everything over `line`, once the phone at the other end is known
    /// to be `new_phone` and knows this one. `stopped` tells whether the rest
    /// of this phone has to go on when that fails.
    async fn give(
        &self,
        line: &Line,
        new_phone: &DeviceId,
        handshake: &[u8; HANDSHAKE_BYTES],
        page: &Page,
        stopped: &mut bool,
    ) -> Result<Imported, Ended> {
        self.meet(line, new_phone, handshake, page).await?;
        let there = files_there(line).await?;
        let about_bytes = files::bytes_in_backup(self.identity.archive(), &there).await?;
        line.send(&Frame::Start { about_bytes }).await?;
        page.show(State::under_way(0, u64::MAX, u64::MAX, about_bytes));
        // Only now: what others send before the new phone has the keys goes
        // to this one alone.
        *stopped = true;
        self.rest.stop().await?;

        let front = self
            .identity
            .backup_front(&self.identity.this_device()?.user_id)
            .await?;
        let room_keys = self.identity.export_room_keys().await?;
        let archive = self.identity.archive().clone();
        let mut export = Export::new(BackupWriter::to_body(&front), Some(room_keys), archive).without(there);
        drop(front);
        // Where the messages and the files begin, once that is known.
        let (messages_from, files_from) = (AtomicU64::new(u64::MAX), AtomicU64::new(u64::MAX));
        let sending = async {
            let mut sent = 0;
            while let Some(bytes) = export.next().await? {
                for piece in bytes.chunks(MAX_DATA_BYTES) {
                    line.send(&Frame::Data(Zeroizing::new(piece.to_vec()))).await?;
                }
                sent += bytes.len() as u64;
                if export.has_keys() {
                    messages_from.fetch_min(sent, Ordering::Relaxed);
                }
                if export.has_messages() && about_bytes > 0 {
                    files_from.fetch_min(sent, Ordering::Relaxed);
                }
            }
            let exported = export.exported();
            line.send(&Frame::End {
                left_out: exported.left_out - exported.cut_short,
                skipped: exported.skipped,
            })
            .await
        };
        let listening = async {
            loop {
                match line.receive().await? {
                    Frame::Taken(done) => {
                        let [messages_from, files_from] =
                            [&messages_from, &files_from].map(|from| from.load(Ordering::Relaxed));
                        page.show(State::under_way(done, messages_from, files_from, about_bytes));
                    }
                    Frame::Done(imported) => return Ok(imported),
                    _ => return Err(Ended::Wrong("something else than how much it has")),
                }
            }
        };
        answered(listening, sending).await
    }

    /// Both phones say who they are, and this one shows the digits for an
    /// account that needs them.
    async fn meet(
        &self,
        line: &Line,
        new_phone: &DeviceId,
        handshake: &[u8; HANDSHAKE_BYTES],
        page: &Page,
    ) -> Result<(), Ended> {
        let nonce = self.identity.needs_digits()?.then(|| self.identity.random());
        let commit = nonce.as_ref().map(|nonce| digits::commitment(handshake, nonce));
        let hello = self.identity.sign_hello(Role::Old, handshake, commit).await?;
        line.send(&Frame::Hello(hello)).await?;
        let Frame::Hello(hello) = line.receive_within(HELLO_LIMIT).await? else {
            return Err(Ended::Wrong("no hello"));
        };
        let checked = self.identity.check_new_phone(&hello, new_phone, handshake).await?;
        checked.map_err(|_| Ended::Here {
            tell: StopReason::NotOwn,
            error: other_phone(),
        })?;
        let Some(nonce) = nonce else {
            return Ok(());
        };
        let Frame::Nonce(of_new) = line.receive_within(ANSWER_LIMIT).await? else {
            return Err(Ended::Wrong("no number for the digits"));
        };
        line.send(&Frame::Nonce(nonce)).await?;
        page.show(State::ShowDigits {
            digits: digits::digits(handshake, &nonce, &of_new),
        });
        Ok(())
    }
}

/// Which files the new phone has already, as it says until it is ready.
async fn files_there(line: &Line) -> Result<HashSet<FileName>, Ended> {
    let mut there = HashSet::new();
    loop {
        match line.receive().await? {
            Frame::Have(names) if there.len() + names.len() <= MAX_FILES_THERE => there.extend(names),
            Frame::Ready => return Ok(there),
            _ => return Err(Ended::Wrong("something else than what it has, and that it is ready")),
        }
    }
}

/// What the new phone answers to the last frame of `sending`, for which
/// `listening` waits meanwhile.
async fn answered<T>(
    listening: impl Future<Output = Result<T, Ended>>,
    sending: impl Future<Output = Result<(), Ended>>,
) -> Result<T, Ended> {
    match select(pin!(listening), pin!(sending)).await {
        // The answer can be here before this phone has looked whether its
        // last frame is out.
        Either::Left((Ok(answer), sending)) => match sending.now_or_never() {
            Some(sent) => sent.map(|()| answer),
            None => Err(Ended::Wrong("done before everything was sent")),
        },
        Either::Left((Err(ended), _)) | Either::Right((Err(ended), _)) => Err(ended),
        Either::Right((Ok(()), listening)) => listening.await,
    }
}

#[cfg(test)]
mod tests {
    use std::future::pending;

    use futures::poll;
    use usir_testkit::clock::ManualClock;
    use usir_testkit::platform::SeededRng;
    use usir_testkit::transport::{LoopbackTransport, loopback_pair};
    use usir_types::Transport as _;

    use super::*;

    /// One thread, so that frames go out while the test waits for the other
    /// end, and only then.
    fn block_on<T>(future: impl Future<Output = T>) -> T {
        let runtime = tokio::runtime::Builder::new_current_thread().build();
        runtime.unwrap().block_on(future)
    }

    fn pair() -> (Line, LoopbackTransport) {
        let clock = Arc::new(ManualClock::default());
        let (here, there, _) = loopback_pair(clock.clone(), Arc::new(SeededRng::new(1)));
        (Line::new(Arc::new(here), clock), there)
    }

    async fn is_done(line: &Line) -> Result<Imported, Ended> {
        match line.receive().await? {
            Frame::Done(imported) => Ok(imported),
            _ => Err(Ended::Wrong("something else")),
        }
    }

    async fn say_done(there: &LoopbackTransport) {
        let done = Frame::Done(Imported::default());
        there.send(done.encode().unwrap()).await.unwrap();
    }

    #[test]
    fn the_answer_may_come_before_this_phone_sees_that_all_is_out() {
        block_on(async {
            let (line, there) = pair();
            let sending = async {
                line.send(&Frame::Ready).await?;
                line.send(&Frame::End {
                    left_out: 0,
                    skipped: 0,
                })
                .await
            };
            let mut both = pin!(answered(is_done(&line), sending));
            // The last frame has to wait for the one before it.
            assert!(poll!(both.as_mut()).is_pending());
            for _ in 0..2 {
                assert!(there.recv().await.unwrap().is_some());
            }
            say_done(&there).await;
            assert_eq!(both.await.unwrap(), Imported::default());
        });
    }

    #[test]
    fn the_new_phone_is_not_done_before_everything_is_out() {
        block_on(async {
            let (line, there) = pair();
            say_done(&there).await;
            let wrong = answered(is_done(&line), pending()).await;
            assert!(matches!(wrong, Err(Ended::Wrong(_))), "{wrong:?}");
        });
    }
}
