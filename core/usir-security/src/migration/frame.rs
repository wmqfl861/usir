// SPDX-License-Identifier: AGPL-3.0-only

//! The frames that the two phones send each other
//! (docs/protocol/wp4-migration.md, section 2): one byte that says which it
//! is, then what is in it.

use std::fmt;

use usir_types::transport::MAX_FRAME_LEN;
use zeroize::Zeroizing;

use crate::backup::files::FileName;
use crate::backup::import::Imported;
use crate::canonical_json::{self, MAX_SAFE_INTEGER, Object, Value};

/// The most bytes of the backup in one [`Frame::Data`].
pub const MAX_DATA_BYTES: usize = MAX_FRAME_LEN - 1;
/// The longest JSON object in a frame.
pub const MAX_JSON_BYTES: usize = 4096;
/// The bytes of a [`Frame::Nonce`].
pub const NONCE_BYTES: usize = 32;
/// The longest reason of a [`Frame::Stop`].
const MAX_REASON_BYTES: usize = 64;
/// How many bytes the name of a file has.
const NAME_BYTES: usize = size_of::<FileName>();
/// The most names in one [`Frame::Have`].
pub const MAX_NAMES: usize = MAX_DATA_BYTES / NAME_BYTES;

/// Why a phone stops the migration.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StopReason {
    /// The user stopped it, or left the page.
    Cancelled,
    /// The other phone is not the account's, or what it sends is not.
    NotOwn,
    /// The user typed wrong digits three times.
    WrongDigits,
    /// Anything else.
    Failed,
}

impl StopReason {
    fn as_str(self) -> &'static str {
        match self {
            Self::Cancelled => "cancelled",
            Self::NotOwn => "not_own",
            Self::WrongDigits => "wrong_digits",
            Self::Failed => "failed",
        }
    }

    /// A reason that this version does not know is [`Self::Failed`].
    fn from_bytes(reason: &[u8]) -> Self {
        [Self::Cancelled, Self::NotOwn, Self::WrongDigits]
            .into_iter()
            .find(|known| known.as_str().as_bytes() == reason)
            .unwrap_or(Self::Failed)
    }
}

/// One frame.
#[derive(PartialEq, Eq)]
pub enum Frame {
    /// Who a phone is, a signed object ([`super::hello`]).
    Hello(String),
    /// A random number for the digits ([`super::digits`]).
    Nonce([u8; NONCE_BYTES]),
    /// The new phone knows the old one, which may send now.
    Ready,
    /// The old phone begins to send.
    Start {
        /// About how many bytes the files of the messages take, for the
        /// progress; 0 when it does not know, or there are none.
        about_bytes: u64,
    },
    /// The next bytes of the backup.
    Data(Zeroizing<Vec<u8>>),
    /// The backup has no more bytes.
    End {
        /// What the old phone could not put into it, and this phone cannot
        /// find out by itself.
        left_out: u64,
        /// The files of [`Self::Have`] that are not in it for that reason,
        /// without the small ones of pictures.
        skipped: u64,
    },
    /// How many bytes of the backup the new phone has taken in.
    Taken(u64),
    /// The new phone has taken everything in.
    Done(Imported),
    /// Still here.
    Alive,
    /// It ends here.
    Stop(StopReason),
    /// The new phone has files with these names already.
    Have(Vec<FileName>),
}

impl Frame {
    /// The frame as it is sent. `None` when it is too long, or has nothing
    /// although it should, which only a [`Frame::Hello`], a [`Frame::Data`]
    /// and a [`Frame::Have`] can.
    pub fn encode(&self) -> Option<Vec<u8>> {
        let (kind, content): (u8, &[u8]) = match self {
            Self::Hello(text) if text.len() <= MAX_JSON_BYTES => (1, text.as_bytes()),
            Self::Nonce(nonce) => (2, nonce),
            Self::Ready => (3, &[]),
            Self::Start { about_bytes } => return Some(json(4, vec![("about_bytes", number(*about_bytes))])),
            Self::Data(bytes) if (1..=MAX_DATA_BYTES).contains(&bytes.len()) => (5, bytes),
            Self::End { left_out, skipped } => {
                let fields = vec![("left_out", number(*left_out)), ("skipped", number(*skipped))];
                return Some(json(6, fields));
            }
            Self::Taken(bytes) => (7, &bytes.to_be_bytes()),
            Self::Done(taken) => {
                let fields = vec![
                    ("conversations", number(taken.conversations)),
                    ("files", number(taken.files)),
                    ("left_out", number(taken.left_out)),
                    ("messages", number(taken.messages)),
                    ("needs_update", Value::Bool(taken.needs_update)),
                    ("room_keys", number(taken.room_keys)),
                    ("unsent", number(taken.unsent)),
                ];
                return Some(json(8, fields));
            }
            Self::Alive => (9, &[]),
            Self::Stop(reason) => (10, reason.as_str().as_bytes()),
            Self::Have(names) if (1..=MAX_NAMES).contains(&names.len()) => (11, names.as_flattened()),
            Self::Hello(_) | Self::Data(_) | Self::Have(_) => return None,
        };
        let mut frame = Vec::with_capacity(1 + content.len());
        frame.push(kind);
        frame.extend_from_slice(content);
        Some(frame)
    }

    /// Reads a frame. `None` for one that this version does not know, or that
    /// is not written as the protocol says.
    pub fn decode(mut frame: Vec<u8>) -> Option<Self> {
        let (&kind, content) = frame.split_first()?;
        Some(match kind {
            1 => Self::Hello(text(content)?.to_owned()),
            2 => Self::Nonce(content.try_into().ok()?),
            3 if content.is_empty() => Self::Ready,
            4 => Self::Start {
                about_bytes: count(&object(content)?, "about_bytes")?,
            },
            5 if !content.is_empty() => {
                frame.drain(..1);
                Self::Data(Zeroizing::new(frame))
            }
            6 => {
                let fields = object(content)?;
                Self::End {
                    left_out: count(&fields, "left_out")?,
                    skipped: count(&fields, "skipped")?,
                }
            }
            7 => Self::Taken(u64::from_be_bytes(content.try_into().ok()?)),
            8 => {
                let fields = object(content)?;
                Self::Done(Imported {
                    conversations: count(&fields, "conversations")?,
                    messages: count(&fields, "messages")?,
                    room_keys: count(&fields, "room_keys")?,
                    files: count(&fields, "files")?,
                    left_out: count(&fields, "left_out")?,
                    needs_update: match fields.get("needs_update")? {
                        Value::Bool(needs_update) => *needs_update,
                        _ => return None,
                    },
                    unsent: count(&fields, "unsent")?,
                    // A phone that is done has got all of it.
                    damaged: false,
                })
            }
            9 if content.is_empty() => Self::Alive,
            10 if content.len() <= MAX_REASON_BYTES && content.is_ascii() => {
                Self::Stop(StopReason::from_bytes(content))
            }
            11 => match content.as_chunks::<NAME_BYTES>() {
                (names, []) if !names.is_empty() => Self::Have(names.to_vec()),
                _ => return None,
            },
            _ => return None,
        })
    }

    /// Which frame it is, for logs: never what is in it.
    pub fn name(&self) -> &'static str {
        match self {
            Self::Hello(_) => "hello",
            Self::Nonce(_) => "nonce",
            Self::Ready => "ready",
            Self::Start { .. } => "start",
            Self::Data(_) => "data",
            Self::End { .. } => "end",
            Self::Taken(_) => "taken",
            Self::Done(_) => "done",
            Self::Alive => "alive",
            Self::Stop(_) => "stop",
            Self::Have(_) => "have",
        }
    }
}

impl fmt::Debug for Frame {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.name())
    }
}

fn json(kind: u8, fields: Vec<(&str, Value)>) -> Vec<u8> {
    let object: Object = fields.into_iter().map(|(key, value)| (key.to_owned(), value)).collect();
    let text = Value::Object(object).to_canonical().expect("numbers in range");
    let mut frame = vec![kind];
    frame.extend_from_slice(text.as_bytes());
    frame
}

/// A count as canonical JSON can hold it.
fn number(count: u64) -> Value {
    Value::Integer(i64::try_from(count).map_or(MAX_SAFE_INTEGER, |count| count.min(MAX_SAFE_INTEGER)))
}

fn text(content: &[u8]) -> Option<&str> {
    let text = std::str::from_utf8(content).ok()?;
    (text.len() <= MAX_JSON_BYTES).then_some(text)
}

fn object(content: &[u8]) -> Option<Object> {
    match canonical_json::parse(text(content)?).ok()? {
        Value::Object(object) => Some(object),
        _ => None,
    }
}

fn count(object: &Object, field: &str) -> Option<u64> {
    u64::try_from(object.get(field)?.as_integer()?).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn imported() -> Imported {
        Imported {
            conversations: 2,
            messages: 700,
            room_keys: 31,
            files: 5,
            left_out: 4,
            needs_update: true,
            unsent: 1,
            damaged: false,
        }
    }

    #[test]
    fn frames_come_back_as_they_were() {
        let largest = Zeroizing::new(vec![7; MAX_DATA_BYTES]);
        let frames = [
            Frame::Hello("{}".to_owned()),
            Frame::Nonce([3; NONCE_BYTES]),
            Frame::Ready,
            Frame::Start { about_bytes: 1 << 40 },
            Frame::Data(Zeroizing::new(vec![0])),
            Frame::Data(largest),
            Frame::End {
                left_out: 5,
                skipped: 6,
            },
            Frame::Taken(u64::MAX),
            Frame::Done(imported()),
            Frame::Alive,
            Frame::Stop(StopReason::Cancelled),
            Frame::Stop(StopReason::NotOwn),
            Frame::Stop(StopReason::WrongDigits),
            Frame::Stop(StopReason::Failed),
            Frame::Have(vec![[1; 16], [2; 16]]),
            Frame::Have(vec![[7; 16]; MAX_NAMES]),
        ];
        for frame in frames {
            let sent = frame.encode().unwrap();
            assert!(sent.len() <= MAX_FRAME_LEN);
            assert!(Frame::decode(sent).as_ref() == Some(&frame), "{frame:?}");
        }
    }

    #[test]
    fn what_is_too_long_is_not_sent() {
        assert_eq!(Frame::Hello("x".repeat(MAX_JSON_BYTES + 1)).encode(), None);
        assert_eq!(Frame::Data(Zeroizing::new(Vec::new())).encode(), None);
        assert_eq!(Frame::Data(Zeroizing::new(vec![0; MAX_DATA_BYTES + 1])).encode(), None);
        assert_eq!(Frame::Have(Vec::new()).encode(), None);
        assert_eq!(Frame::Have(vec![[0; 16]; MAX_NAMES + 1]).encode(), None);
    }

    #[test]
    fn counts_stay_in_the_range_of_json() {
        let sent = Frame::Start { about_bytes: u64::MAX }.encode().unwrap();
        assert!(sent.ends_with(b"{\"about_bytes\":9007199254740991}"));
    }

    #[test]
    fn other_frames_are_refused() {
        let refused: [&[u8]; 19] = [
            b"",
            &[0],
            &[12],
            &[11],
            &[11; 32],
            &[2, 1, 2, 3],
            &[3, 0],
            b"\x04",
            b"\x04[]",
            b"\x04{\"about_bytes\":-1}",
            b"\x04{\"about_bytes\":1,\"about_bytes\":2}",
            b"\x05",
            b"\x06{}",
            b"\x07\0\0\0\0\0\0\x01",
            b"\x08{\"conversations\":1}",
            &[9, 9],
            b"\x0acancelled\xff",
            &[10; 70],
            b"\x01\xff",
        ];
        for frame in refused {
            assert!(Frame::decode(frame.to_vec()).is_none(), "{frame:?}");
        }
        let mut long = vec![1];
        long.resize(MAX_JSON_BYTES + 2, b' ');
        assert!(Frame::decode(long).is_none());
    }

    #[test]
    fn later_versions_may_say_more() {
        let start = b"\x04{\"about_bytes\":9,\"model\":3}".to_vec();
        assert!(Frame::decode(start) == Some(Frame::Start { about_bytes: 9 }));
        let stop = b"\x0abattery_low".to_vec();
        assert!(Frame::decode(stop) == Some(Frame::Stop(StopReason::Failed)));
    }
}
