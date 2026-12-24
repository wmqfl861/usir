// SPDX-License-Identifier: AGPL-3.0-only

//! Files on their way to the homeserver and back, a piece at a time: the SDK
//! would have all of a file in the memory. The requests go with a client of
//! their own ([`crate::http::for_files`]).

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
    use bytes::Bytes;
    use matrix_sdk::ruma::exports::http::{Request, Response};
    use usir_types::ErrorKind;

    use super::*;
    use crate::http::tests::{Homeserver, client_for_files};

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

    /// Over HTTP/2, where the connection stays, whoever uploads hears at once
    /// that the server does not want the file, and why there is no more of it.
    #[tokio::test]
    async fn an_upload_that_ends_early_says_why() {
        let server = Homeserver::new(|number, mut connection| async move {
            assert_eq!(number, 0, "one connection for all");
            while let Some(Ok((request, respond))) = connection.accept().await {
                tokio::spawn(answer(request, respond));
            }
        })
        .await;
        let client = client_for_files();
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
}
