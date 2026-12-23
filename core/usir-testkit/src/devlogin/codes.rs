// SPDX-License-Identifier: AGPL-3.0-only

//! The codes that the development server sends: mails end in Mailpit, text
//! messages at the SMS stand-in (`fakes`).

use serde_json::Value;
use usir_types::{Result, UsirError};

use super::{DevServer, network, read_json};

/// The mail inbox of the development environment, on the host.
pub const DEFAULT_MAILPIT: &str = "http://127.0.0.1:8025";

/// Environment variable that points the tests at another inbox.
pub const MAILPIT_ENV: &str = "USIR_DEV_MAILPIT";

/// `text` as a value in a query.
pub(super) fn query_value(text: &str) -> String {
    text.bytes()
        .map(|byte| match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => char::from(byte).to_string(),
            _ => format!("%{byte:02X}"),
        })
        .collect()
}

/// The code in the text of a message: the only number of six digits, which
/// a message in two languages has twice.
fn code_in(message: &Value, field: &str) -> Result<String> {
    let text = message[field].as_str().unwrap_or_default();
    let numbers = text.split(|c: char| !c.is_ascii_digit());
    let mut codes = numbers.filter(|number| number.len() == 6);
    match codes.next() {
        Some(code) if codes.all(|other| other == code) => Ok(code.to_owned()),
        _ => Err(UsirError::internal("the message has no code, or more than one")),
    }
}

impl DevServer {
    /// The code in the last mail to `address`.
    pub async fn mail_code(&self, address: &str) -> Result<String> {
        let query = query_value(&format!("to:\"{address}\""));
        // The newest one comes first.
        let url = format!("{}/api/v1/search?query={query}&limit=1", self.mailpit_url);
        let found = self.get_outside(&url).await?;
        let id = found["messages"][0]["ID"].as_str();
        let id = id.ok_or_else(|| UsirError::internal("no mail to that address"))?;
        let url = format!("{}/api/v1/message/{id}", self.mailpit_url);
        code_in(&self.get_outside(&url).await?, "Text")
    }

    /// The code in the last text message to `number`.
    pub async fn sms_code(&self, number: &str) -> Result<String> {
        let url = format!("{}/_fake/sms?to={}", self.fakes_url, query_value(number));
        let found = self.get_outside(&url).await?;
        let last = found["messages"].as_array().and_then(|messages| messages.last());
        code_in(
            last.ok_or_else(|| UsirError::internal("no text message to that number"))?,
            "text",
        )
    }

    pub(super) async fn get_outside(&self, url: &str) -> Result<Value> {
        let what = "messages from outside";
        let response = self.http.get(url).send().await.map_err(|e| network(what, &e))?;
        read_json(what, response).await
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn finds_the_code_in_a_message() {
        let code = |text: &str| code_in(&json!({ "Text": text }), "Text");
        assert_eq!(code("验证码：012345，10 分钟内有效。").unwrap(), "012345");
        assert_eq!(code("验证码：012345。\nYour code: 012345.").unwrap(), "012345");
        for text in ["", "12345", "1234567", "012345 or 678901"] {
            assert!(code(text).is_err(), "{text}");
        }
    }

    #[test]
    fn addresses_go_into_a_query() {
        assert_eq!(query_value("to:\"a.b@c\""), "to%3A%22a.b%40c%22");
        assert_eq!(query_value("+86138"), "%2B86138");
    }
}
