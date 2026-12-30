// SPDX-License-Identifier: AGPL-3.0-only

//! What a request says that failed because of the server's certificate.

use std::error::Error;
use std::io;

use rustls::CertificateError;

/// Whether `error` comes from a certificate that is not good at the time that
/// this phone has ([`CERTIFICATE_DATE`](crate::error::codes::CERTIFICATE_DATE)).
pub fn is_about_the_date(error: &(dyn Error + 'static)) -> bool {
    let mut next = Some(error);
    while let Some(error) = next {
        if let Some(rustls::Error::InvalidCertificate(why)) = error.downcast_ref() {
            return is_out_of_date(why);
        }
        next = match error.downcast_ref::<io::Error>() {
            // It names the cause of what it holds, and not that itself.
            Some(error) => error.get_ref().map(|held| held as &(dyn Error + 'static)),
            None => error.source(),
        };
    }
    false
}

fn is_out_of_date(why: &CertificateError) -> bool {
    match why {
        CertificateError::Expired
        | CertificateError::ExpiredContext { .. }
        | CertificateError::NotValidYet
        | CertificateError::NotValidYetContext { .. } => true,
        // From Apple's systems comes only their text, which ends with their
        // number: errSecCertificateExpired or errSecCertificateNotValidYet.
        CertificateError::Other(error) => {
            let text = error.to_string();
            text.ends_with(": -67818") || text.ends_with(": -67819")
        }
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use rustls::OtherError;

    use super::*;

    /// As a request holds it: an error of the connection in another one.
    fn failed(why: CertificateError) -> io::Error {
        io::Error::other(io::Error::other(rustls::Error::InvalidCertificate(why)))
    }

    #[test]
    fn only_the_date_is_about_the_date() {
        let apple = |text: &str| {
            let error: Box<dyn Error + Send + Sync> = text.into();
            failed(CertificateError::Other(OtherError(Arc::from(error))))
        };
        for (error, expected) in [
            (failed(CertificateError::Expired), true),
            (failed(CertificateError::NotValidYet), true),
            (
                apple("\u{201c}example.org\u{201d} certificate is expired: -67818"),
                true,
            ),
            (
                apple("\u{201c}example.org\u{201d} certificate is not valid yet: -67819"),
                true,
            ),
            (
                apple("\u{201c}example.org\u{201d} certificate is not trusted: -67843"),
                false,
            ),
            (failed(CertificateError::UnknownIssuer), false),
            (io::Error::other(rustls::Error::DecryptError), false),
            (io::ErrorKind::ConnectionRefused.into(), false),
        ] {
            assert_eq!(is_about_the_date(&error), expected, "{error}");
        }
    }
}
