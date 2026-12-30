// SPDX-License-Identifier: AGPL-3.0-only

//! A server on this computer whose certificate is not good today. To a phone
//! whose date is far off, all servers look like that.

use std::sync::Arc;

use rcgen::{CertificateParams, KeyPair, date_time_ymd};
use rustls::ServerConfig;
use rustls::crypto::aws_lc_rs;
use rustls::pki_types::PrivatePkcs8KeyDer;
use tokio::net::TcpListener;
use tokio_rustls::TlsAcceptor;

/// Starts one with a certificate for `localhost` that is good in `year` only,
/// and gives its name with the port. Nobody gets further than that.
///
/// # Panics
///
/// When this computer has no port for it.
pub async fn with_certificate_of(year: i32) -> String {
    let key = KeyPair::generate().expect("a key");
    let mut certificate = CertificateParams::new(["localhost".to_owned()]).expect("a name");
    certificate.not_before = date_time_ymd(year, 1, 1);
    certificate.not_after = date_time_ymd(year, 12, 31);
    let certificate = certificate.self_signed(&key).expect("a certificate");
    let config = ServerConfig::builder_with_provider(Arc::new(aws_lc_rs::default_provider()))
        .with_safe_default_protocol_versions()
        .expect("the versions of TLS")
        .with_no_client_auth()
        .with_single_cert(
            vec![certificate.der().clone()],
            PrivatePkcs8KeyDer::from(key.serialize_der()).into(),
        )
        .expect("a certificate with its key");
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("a free port");
    let port = listener.local_addr().expect("its address").port();
    let acceptor = TlsAcceptor::from(Arc::new(config));
    tokio::spawn(async move {
        while let Ok((stream, _)) = listener.accept().await {
            // Whoever does not like the certificate hangs up.
            let _ = acceptor.accept(stream).await;
        }
    });
    format!("localhost:{port}")
}
