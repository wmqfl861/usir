// SPDX-License-Identifier: AGPL-3.0-only

//! Files on their way to a homeserver and back, against a small server in the
//! test: what the client asks for, that only a whole file goes there, that
//! the bytes come as the server sends them, and what becomes of refusals and
//! connections that break. Last, that `usir-media` opens what the SDK
//! encrypts, and the other way round, as other clients do.

use std::io::{self, BufRead, BufReader, Cursor, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

use futures::{StreamExt, TryStreamExt, stream};
use matrix_sdk_base::crypto::{AttachmentDecryptor, AttachmentEncryptor};
use matrix_sdk_base::ruma::events::room::EncryptedFile;
use serde_json::{from_value, json, to_value};
use usir_matrix::{MatrixClient, MatrixConfig};
use usir_media::cipher::{Decryption, Encryption, Key, Secret};
use usir_testkit::platform::SeededRng;
use usir_types::error::codes::{M_LIMIT_EXCEEDED, M_NOT_FOUND, M_UNKNOWN, NO_SESSION};
use usir_types::matrix::Session;
use usir_types::media::MediaStream;
use usir_types::{DeviceId, ErrorKind, MatrixGateway, MediaUri, Result, UserId, UsirError};

const VERSIONS: &str = r#"{"versions":["v1.1","v1.7","v1.11","v1.12"]}"#;

/// What the server was asked.
struct Asked {
    /// Method and path.
    line: String,
    /// The headers, in lower case.
    headers: Vec<String>,
    body: Vec<u8>,
    /// Whether all of the body came.
    is_whole: bool,
}

impl Asked {
    /// The value of the header `name`, in lower case.
    fn header(&self, name: &str) -> Option<&str> {
        let mut headers = self.headers.iter().filter_map(|header| header.split_once(": "));
        headers.find_map(|(known, value)| (known == name).then_some(value))
    }
}

/// Answers a request.
type Answers = dyn Fn(&mut TcpStream) -> io::Result<()> + Send + Sync;

/// A homeserver that tells what it was asked about files.
struct Homeserver {
    url: String,
    asked: Mutex<Receiver<Asked>>,
}

impl Homeserver {
    fn new(answers: impl Fn(&mut TcpStream) -> io::Result<()> + Send + Sync + 'static) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").expect("listen");
        let url = format!("http://{}", listener.local_addr().expect("address"));
        let (tell, asked) = channel();
        let answers = Arc::new(answers);
        thread::spawn(move || {
            for stream in listener.incoming().map_while(io::Result::ok) {
                let (answers, tell) = (Arc::clone(&answers), tell.clone());
                // The client may be gone.
                thread::spawn(move || drop(serve(stream, &*answers, &tell)));
            }
        });
        Self {
            url,
            asked: Mutex::new(asked),
        }
    }

    /// Answers everything with `status` and `body`.
    fn answering(status: u16, body: impl AsRef<str>) -> Self {
        let answer = written(status, body.as_ref());
        Self::new(move |stream| stream.write_all(answer.as_bytes()))
    }

    fn next(&self) -> Option<Asked> {
        self.asked.lock().unwrap().recv_timeout(Duration::from_secs(10)).ok()
    }

    fn is_unasked(&self) -> bool {
        self.asked.lock().unwrap().try_recv().is_err()
    }
}

fn written(status: u16, body: &str) -> String {
    format!(
        "HTTP/1.1 {status} Answer\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    )
}

/// Reads one request, answers it and closes the connection.
fn serve(mut stream: TcpStream, answers: &Answers, tell: &Sender<Asked>) -> io::Result<()> {
    let mut reader = BufReader::new(stream.try_clone()?);
    let head: Vec<String> = (&mut reader)
        .lines()
        .take_while(|line| line.as_ref().is_ok_and(|line| !line.is_empty()))
        .collect::<io::Result<_>>()?;
    let (line, headers) = head.split_first().ok_or(io::ErrorKind::UnexpectedEof)?;
    // The SDK asks for other things as well.
    if line.contains("/_matrix/client/versions") {
        return stream.write_all(written(200, VERSIONS).as_bytes());
    }
    if !line.contains("/media/") {
        return stream.write_all(written(404, "{}").as_bytes());
    }
    let mut asked = Asked {
        line: line.trim_end_matches(" HTTP/1.1").to_owned(),
        headers: headers.iter().map(|header| header.to_ascii_lowercase()).collect(),
        body: Vec::new(),
        is_whole: false,
    };
    let length = asked
        .header("content-length")
        .map_or(0, |length| length.parse().unwrap());
    let _ = reader.take(length).read_to_end(&mut asked.body);
    asked.is_whole = asked.body.len() as u64 == length;
    let is_whole = asked.is_whole;
    let _ = tell.send(asked);
    if is_whole { answers(&mut stream) } else { Ok(()) }
}

async fn client(server: &Homeserver, is_logged_in: bool) -> (tempfile::TempDir, MatrixClient) {
    let dir = tempfile::tempdir().unwrap();
    let mut key = [0; 32];
    getrandom::fill(&mut key).unwrap();
    let client = MatrixClient::new(MatrixConfig::new(&server.url, dir.path()), &key);
    let client = client.await.unwrap();
    if is_logged_in {
        let session = Session {
            user_id: UserId::new("@alice:files.usir.test"),
            device_id: DeviceId::new("ALICEDEVICE"),
            access_token: "s3cret".to_owned(),
            refresh_token: None,
        };
        client.restore_session(session).await.unwrap();
    }
    (dir, client)
}

fn uri() -> MediaUri {
    MediaUri::parse("mxc://files.usir.test:8448/Abc_-9").unwrap()
}

/// These come one by one, so that each has left before the next one.
fn bytes(pieces: Vec<Result<Vec<u8>>>) -> MediaStream {
    let next = async |piece| {
        tokio::task::yield_now().await;
        piece
    };
    stream::iter(pieces).then(next).boxed()
}

/// Sends a file of one byte.
async fn send(client: &MatrixClient) -> Result<()> {
    client
        .upload_media(&uri(), "image/jpeg", 1, bytes(vec![Ok(vec![1])]))
        .await
}

fn kind_and_code<T>(result: Result<T>) -> (ErrorKind, String) {
    let error = result.err().expect("an error");
    assert!(!error.message.contains("Abc_-9"), "{}", error.message);
    (error.kind, error.code)
}

#[test]
fn an_address_is_reserved() {
    usir_testkit::block_on(async {
        let server = Homeserver::answering(
            200,
            r#"{"content_uri":"mxc://files.usir.test/new","unused_expires_at":1}"#,
        );
        let (_dir, alice) = client(&server, true).await;
        assert_eq!(
            alice.reserve_media().await.unwrap().as_str(),
            "mxc://files.usir.test/new"
        );
        assert_eq!(server.next().unwrap().line, "POST /_matrix/media/v1/create");

        let too_many = r#"{"errcode":"M_LIMIT_EXCEEDED","error":"Too Many Requests","retry_after_ms":100}"#;
        let server = Homeserver::answering(429, too_many);
        let (_dir, alice) = client(&server, true).await;
        let refused = alice.reserve_media().await.unwrap_err();
        assert_eq!(
            (refused.kind, refused.code.as_str(), refused.retry_after_ms),
            (ErrorKind::RateLimited, M_LIMIT_EXCEEDED, Some(100))
        );

        for no_address in ["mxc://files.usir.test/../new", "https://files.usir.test/new", ""] {
            let answer = format!(r#"{{"content_uri":"{no_address}"}}"#);
            let (_dir, alice) = client(&Homeserver::answering(200, answer), true).await;
            assert_eq!(kind_and_code(alice.reserve_media().await).0, ErrorKind::Internal);
        }
    });
}

#[test]
fn a_file_goes_to_its_address() {
    usir_testkit::block_on(async {
        let server = Homeserver::answering(200, "{}");
        let (_dir, alice) = client(&server, true).await;
        let pieces = [vec![1; 100_000], Vec::new(), vec![2; 200_000], vec![3]];
        let whole = pieces.concat();
        let pieces = bytes(pieces.map(Ok).to_vec());
        alice.upload_media(&uri(), "image/jpeg", 300_001, pieces).await.unwrap();
        let asked = server.next().unwrap();
        assert_eq!(asked.line, "PUT /_matrix/media/v3/upload/files.usir.test:8448/Abc_-9");
        assert_eq!(asked.header("authorization"), Some("bearer s3cret"));
        assert_eq!(asked.header("content-type"), Some("image/jpeg"));
        assert!(asked.is_whole && asked.body == whole);
    });
}

/// A change of the phone ends the sync that waits. The connections from before
/// may lead nowhere as well, without anybody saying so.
#[test]
fn after_a_change_of_the_phone_files_have_new_connections() {
    usir_testkit::block_on(async {
        // Takes one file after another over a connection.
        let (tell, files) = channel();
        let server = Homeserver::new(move |stream| {
            loop {
                let _ = tell.send(stream.peer_addr()?);
                stream.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\n{}")?;
                let (mut head, mut byte) = (Vec::new(), [0]);
                while !head.ends_with(b"\r\n\r\n") {
                    stream.read_exact(&mut byte)?;
                    head.extend(byte);
                }
                stream.read_exact(&mut byte)?;
            }
        });
        let (_dir, alice) = client(&server, true).await;
        let connection = async || {
            send(&alice).await.unwrap();
            files.recv().unwrap()
        };
        // It takes a moment until a connection is free for the next file.
        let mut last = connection().await;
        let last = loop {
            let next = connection().await;
            if next == last {
                break last;
            }
            last = next;
        };
        alice.interrupt_sync();
        assert_ne!(connection().await, last);
    });
}

/// The server has nothing of a file of which it did not get everything, so it
/// is said here why it did not.
#[test]
fn only_a_whole_file_goes_there() {
    usir_testkit::block_on(async {
        let server = Homeserver::answering(200, "{}");
        let (_dir, alice) = client(&server, true).await;
        let damaged = UsirError::new(ErrorKind::Internal, "USIR_ARCHIVE_FILE_DAMAGED", "damaged");
        let some = || Ok(vec![1; 100]);
        for (pieces, expected) in [
            (vec![some(), Err(damaged.clone())], Some(damaged)),
            (vec![some()], None),
            (vec![some(), some(), some()], None),
        ] {
            let refused = alice.upload_media(&uri(), "image/jpeg", 250, bytes(pieces)).await;
            let refused = refused.unwrap_err();
            match expected {
                Some(expected) => assert_eq!(refused, expected),
                None => assert_eq!(refused.kind, ErrorKind::InvalidInput),
            }
            let asked = server.next().unwrap();
            assert!(!asked.is_whole && asked.body.len() <= 200, "{}", asked.body.len());
        }
        let refused = alice
            .upload_media(&uri(), "image/jpeg\r\nx: y", 0, bytes(Vec::new()))
            .await;
        assert_eq!(refused.unwrap_err().kind, ErrorKind::InvalidInput);
        assert!(server.is_unasked());
    });
}

#[test]
fn a_file_comes_as_the_server_sends_it() {
    usir_testkit::block_on(async {
        let (go_on, goes_on) = channel::<()>();
        let goes_on = Mutex::new(goes_on);
        let server = Homeserver::new(move |stream| {
            stream.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 200\r\nConnection: close\r\n\r\n")?;
            stream.write_all(&[1; 100])?;
            // The first time all of it comes, then the connection breaks.
            if goes_on.lock().unwrap().recv().is_ok() {
                stream.write_all(&[2; 100])?;
            }
            Ok(())
        });
        let (_dir, alice) = client(&server, true).await;

        let mut file = alice.download_media(&uri()).await.unwrap();
        let asked = server.next().unwrap();
        assert_eq!(
            asked.line,
            "GET /_matrix/client/v1/media/download/files.usir.test:8448/Abc_-9?timeout_ms=0"
        );
        assert_eq!(asked.header("authorization"), Some("bearer s3cret"));
        // A server that packs it says no longer how long it is.
        assert_eq!(asked.header("accept-encoding"), None);
        assert_eq!(file.size, Some(200));
        assert_eq!(file.bytes.try_next().await.unwrap(), Some(vec![1; 100]));
        go_on.send(()).unwrap();
        assert_eq!(file.bytes.try_concat().await.unwrap(), [2; 100]);

        let mut file = alice.download_media(&uri()).await.unwrap();
        assert_eq!(file.bytes.try_next().await.unwrap(), Some(vec![1; 100]));
        drop(go_on);
        let broken = file.bytes.next().await.expect("not the end");
        assert_eq!(kind_and_code(broken).0, ErrorKind::Network);
        assert!(file.bytes.next().await.is_none());
    });
}

#[test]
fn refusals_have_their_reason() {
    usir_testkit::block_on(async {
        let long = format!("<html>{}</html>", "x".repeat(100_000));
        for (status, answer, expected) in [
            (404, r#"{"errcode":"M_NOT_FOUND"}"#, (ErrorKind::NotFound, M_NOT_FOUND)),
            (
                409,
                r#"{"errcode":"M_CANNOT_OVERWRITE_MEDIA"}"#,
                (ErrorKind::Conflict, "M_CANNOT_OVERWRITE_MEDIA"),
            ),
            (
                504,
                r#"{"errcode":"M_NOT_YET_UPLOADED"}"#,
                (ErrorKind::Unavailable, "M_NOT_YET_UPLOADED"),
            ),
            // Not from the homeserver itself.
            (502, &long, (ErrorKind::Unavailable, M_UNKNOWN)),
        ] {
            let server = Homeserver::answering(status, answer);
            let (_dir, alice) = client(&server, true).await;
            let expected = (expected.0, expected.1.to_owned());
            assert_eq!(kind_and_code(alice.download_media(&uri()).await), expected);
            assert_eq!(kind_and_code(send(&alice).await), expected);
        }
    });
}

/// A server that sends the app elsewhere would tell somebody else who asks
/// for which file.
#[test]
fn nobody_else_is_asked() {
    usir_testkit::block_on(async {
        let elsewhere = Homeserver::answering(200, "{}");
        let answer = format!(
            "HTTP/1.1 307 Answer\r\nLocation: {}/media/file\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
            elsewhere.url
        );
        let server = Homeserver::new(move |stream| stream.write_all(answer.as_bytes()));
        let (_dir, alice) = client(&server, true).await;
        assert!(alice.download_media(&uri()).await.is_err());
        assert!(send(&alice).await.is_err());
        assert!(elsewhere.is_unasked());
    });
}

#[test]
fn files_need_a_login() {
    usir_testkit::block_on(async {
        let server = Homeserver::answering(200, "{}");
        let (_dir, nobody) = client(&server, false).await;
        let expected = (ErrorKind::Unauthorized, NO_SESSION.to_owned());
        assert_eq!(kind_and_code(nobody.reserve_media().await), expected);
        assert_eq!(kind_and_code(nobody.download_media(&uri()).await), expected);
        assert_eq!(kind_and_code(send(&nobody).await), expected);
        assert!(server.is_unasked());
    });
}

#[test]
fn what_the_sdk_encrypts_can_be_read() {
    // Whole blocks of the cipher, a part of one, and nothing.
    for length in [160_000_u64, 100_007, 1, 0] {
        let file: Vec<u8> = (0..length).map(|number| (number * number % 251) as u8).collect();
        let mut plain = &file[..];
        let mut encryptor = AttachmentEncryptor::new(&mut plain);
        let mut encrypted = Vec::new();
        encryptor.read_to_end(&mut encrypted).unwrap();
        let mut says = to_value(encryptor.finish()).unwrap();
        says["url"] = json!(uri());

        let secret = Secret::read(&says).expect("a file that this app can read");
        let mut decryption = Decryption::new(&secret);
        // They come as the network brings them.
        for piece in encrypted.chunks_mut(10_007) {
            decryption.open(piece);
        }
        assert!(decryption.is_right());
        assert_eq!(encrypted, file);
    }
}

#[test]
fn the_sdk_can_read_what_this_app_encrypts() {
    for length in [160_000_u64, 100_007, 1, 0] {
        let file: Vec<u8> = (0..length).map(|number| (number * number % 251) as u8).collect();
        let key = Key::generate(&SeededRng::new(length));
        let mut encryption = Encryption::new(Some(&key));
        let mut encrypted = file.clone();
        // They go as they come from the disk.
        for piece in encrypted.chunks_mut(10_007) {
            encryption.seal(piece);
        }
        let says: EncryptedFile = from_value(key.file(&uri(), &encryption.sha256())).unwrap();

        let mut encrypted = Cursor::new(encrypted);
        let mut decryptor = AttachmentDecryptor::new(&mut encrypted, says.into()).unwrap();
        let mut decrypted = Vec::new();
        decryptor.read_to_end(&mut decrypted).unwrap();
        assert_eq!(decrypted, file);
    }
}
