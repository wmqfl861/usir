// SPDX-License-Identifier: AGPL-3.0-only

//! Files on their way to the homeserver and back, a piece at a time: the SDK
//! would have all of a file in the memory. The requests go with clients of
//! their own ([`crate::http::Files`]).

use std::sync::{Arc, Mutex, PoisonError};

use futures::{Stream, StreamExt, TryStreamExt, stream};
use matrix_sdk::reqwest::header::{CONTENT_LENGTH, CONTENT_TYPE, HeaderValue};
use matrix_sdk::reqwest::{Body, RequestBuilder};
use serde::de::IgnoredAny;
use usir_types::media::{MediaDownload, MediaStream};
use usir_types::{Result, UsirError};

use crate::request::{answer, begin, failed};

const UPLOAD: &str = "upload a file";
const DOWNLOAD: &str = "download a file";

/// The most bytes of an answer that is no file.
const MOST: usize = 64 * 1024;

/// Sends the `size` bytes of a file with `request`.
pub(crate) async fn upload(request: RequestBuilder, media_type: &str, size: u64, bytes: MediaStream) -> Result<()> {
    let media_type = HeaderValue::from_str(media_type).map_err(|_| UsirError::invalid_input("not a media type"))?;
    let broken = Arc::<Mutex<Option<UsirError>>>::default();
    let bytes = exactly(size, bytes).inspect_err({
        let broken = Arc::clone(&broken);
        move |e| *broken.lock().unwrap_or_else(PoisonError::into_inner) = Some(e.clone())
    });
    let request = request
        .header(CONTENT_TYPE, media_type)
        // Synapse takes nothing without it.
        .header(CONTENT_LENGTH, size)
        .body(Body::wrap_stream(bytes));
    let taken = answer::<IgnoredAny>(UPLOAD, request, MOST).await;
    // The request does not say why it ended.
    let broken = broken.lock().unwrap_or_else(PoisonError::into_inner).take();
    match broken {
        Some(error) => Err(error),
        None => taken.map(drop),
    }
}

/// `bytes`, of which there have to be `size`.
fn exactly(size: u64, bytes: MediaStream) -> impl Stream<Item = Result<Vec<u8>>> + Send {
    stream::try_unfold((bytes, size), |(mut bytes, left)| async move {
        let wrong = || UsirError::invalid_input("a file is not as long as it was said to be");
        match bytes.try_next().await? {
            Some(some) => {
                let left = left.checked_sub(some.len() as u64).ok_or_else(wrong)?;
                Ok(Some((some, (bytes, left))))
            }
            None if left == 0 => Ok(None),
            None => Err(wrong()),
        }
    })
}

/// Asks for a file with `request`.
pub(crate) async fn download(request: RequestBuilder) -> Result<MediaDownload> {
    let response = begin(DOWNLOAD, request, MOST).await?;
    let size = response.content_length();
    let bytes = stream::try_unfold(response, |mut response| async move {
        let some = response.chunk().await.map_err(|e| failed(DOWNLOAD, &e))?;
        Ok(some.map(|some| (some.into(), response)))
    });
    Ok(MediaDownload {
        size,
        bytes: bytes.boxed(),
    })
}

#[cfg(test)]
mod tests {
    use std::pin::pin;
    use std::thread;
    use std::time::Duration;

    use bytes::Bytes;
    use futures::future::{Either, select};
    use matrix_sdk::ruma::exports::http::{Request, Response};
    use tokio::io::{AsyncReadExt, AsyncWriteExt, copy};
    use tokio::net::{TcpListener, TcpStream};
    use tokio::sync::Notify;
    use tokio::time::Instant;
    use usir_types::ErrorKind;

    use super::*;
    use crate::http::tests::{Connection, Homeserver, files};

    /// Takes a file at `/file`, and none at another path, without a look at it.
    async fn answer(mut request: Request<h2::RecvStream>, mut respond: h2::server::SendResponse<Bytes>) {
        let is_taken = request.uri().path() == "/file";
        let body = request.body_mut();
        while is_taken && let Some(some) = body.data().await {
            let Ok(some) = some else {
                return;
            };
            body.flow_control().release_capacity(some.len()).unwrap();
        }
        let (status, answer) = match is_taken {
            true => (200, "{}"),
            false => (413, r#"{"errcode":"M_TOO_LARGE"}"#),
        };
        let head = Response::builder().status(status).body(()).unwrap();
        let mut body = respond.send_response(head, false).unwrap();
        body.send_data(answer.into(), true).unwrap();
    }

    async fn answer_all(mut connection: Connection) {
        while let Some(Ok((request, respond))) = connection.accept().await {
            tokio::spawn(answer(request, respond));
        }
    }

    /// The time of a paused runtime goes on whenever nobody has anything to
    /// do, also while the system still has something on its way from one
    /// socket to another. With this it waits for that.
    #[expect(clippy::disallowed_methods, reason = "it is about the time of the runtime")]
    async fn wait_for_the_system() {
        loop {
            tokio::time::sleep(Duration::from_millis(250)).await;
            thread::sleep(Duration::from_millis(1));
        }
    }

    /// Stands between the phone and `server`, for one connection, as a network
    /// that takes 128 kbit/s from the phone. Gives the address to use.
    async fn slow_network(server: &Homeserver) -> String {
        let server = server.url.strip_prefix("http://").unwrap().to_owned();
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        tokio::spawn(async move {
            let (phone, _) = listener.accept().await.unwrap();
            let server = TcpStream::connect(server).await.unwrap();
            let (mut from_phone, mut to_phone) = phone.into_split();
            let (mut from_server, mut to_server) = server.into_split();
            tokio::spawn(async move { copy(&mut from_server, &mut to_phone).await });
            let mut some = [0; 4096];
            while let Ok(length @ 1..) = from_phone.read(&mut some).await {
                #[expect(clippy::disallowed_methods, reason = "it goes by the time of the runtime")]
                tokio::time::sleep(Duration::from_secs(length as u64) / (16 << 10)).await;
                if to_server.write_all(&some[..length]).await.is_err() {
                    break;
                }
            }
        });
        url
    }

    /// The server hears whether it is still there only after all that has been
    /// written of the file. The client for downloads takes that for a dead
    /// connection, and every further try would end the same way.
    #[tokio::test(start_paused = true)]
    async fn an_upload_gets_through_a_slow_network() {
        tokio::spawn(wait_for_the_system());
        let server = Homeserver::new(|_, connection| answer_all(connection)).await;
        let clients = files().clients().unwrap();
        for (client, gets_through) in [(clients.uploads, true), (clients.downloads, false)] {
            let url = slow_network(&server).await;
            let request = client.put(format!("{url}/file"));
            let bytes = stream::iter(vec![Ok(vec![1; 500_000]); 3]).boxed();
            let begin = Instant::now();
            let taken = upload(request, "image/jpeg", 1_500_000, bytes).await;
            assert_eq!(taken.is_ok(), gets_through, "{taken:?}");
            assert_eq!(begin.elapsed() > Duration::from_secs(90), gets_through);
        }
    }

    /// Over HTTP/2, where the connection stays, whoever uploads hears at once
    /// that the server does not want the file, and why there is no more of it.
    #[tokio::test]
    async fn an_upload_that_ends_early_says_why() {
        let server = Homeserver::new(|number, connection| {
            assert_eq!(number, 0, "one connection for all");
            answer_all(connection)
        })
        .await;
        let client = files().clients().unwrap().uploads;
        let upload = async |path: &str, rest: MediaStream| {
            let request = client.put(format!("{}{path}", server.url));
            let bytes = stream::iter([Ok(vec![1; 500_000])]).chain(rest);
            upload(request, "image/jpeg", 1_000_000, bytes.boxed()).await
        };

        let refused = upload("/other", stream::pending().boxed()).await.unwrap_err();
        assert_eq!(
            (refused.kind, refused.code.as_str()),
            (ErrorKind::InvalidInput, "M_TOO_LARGE")
        );

        let damaged = UsirError::new(ErrorKind::Internal, "USIR_ARCHIVE_FILE_DAMAGED", "damaged");
        let broken = stream::iter([Err(damaged.clone())]).boxed();
        assert_eq!(upload("/file", broken).await, Err(damaged));

        let rest = stream::iter([Ok(vec![2; 500_000])]).boxed();
        assert_eq!(upload("/file", rest).await, Ok(()));
    }

    /// A connection can be dead without anybody saying so. Until that is found
    /// out, every further file would go the same way.
    #[tokio::test]
    async fn an_upload_that_is_given_up_leaves_its_connection() {
        // The first connection takes one file and is silent from then on.
        let is_waiting = Arc::new(Notify::new());
        let server = Homeserver::new({
            let is_waiting = Arc::clone(&is_waiting);
            move |number, mut connection| {
                let is_waiting = Arc::clone(&is_waiting);
                async move {
                    if number > 0 {
                        return answer_all(connection).await;
                    }
                    let (request, respond) = connection.accept().await.unwrap().unwrap();
                    tokio::spawn(answer(request, respond));
                    let mut unanswered = Vec::new();
                    while let Some(Ok(request)) = connection.accept().await {
                        unanswered.push(request);
                        is_waiting.notify_one();
                    }
                }
            }
        })
        .await;
        let files = files();
        let upload = async || {
            let request = files.clients()?.uploads.put(format!("{}/file", server.url));
            let bytes = stream::iter([Ok(vec![1; 9000])]).boxed();
            files.run(upload(request, "image/jpeg", 9000, bytes)).await
        };
        assert_eq!(upload().await, Ok(()));
        {
            let given_up = pin!(upload());
            let is_waiting = pin!(is_waiting.notified());
            assert!(matches!(select(given_up, is_waiting).await, Either::Right(_)));
        }
        assert_eq!(upload().await, Ok(()));
    }
}
