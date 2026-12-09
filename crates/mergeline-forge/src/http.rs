//! The HTTP client both forges share: JSON in and out, paging, and errors
//! turned into [`ForgeError`].

use std::time::Duration;

use mergeline_core::review::ForgeKind;
use serde::de::DeserializeOwned;
use serde_json::Value;
use ureq::Agent;

use crate::{ForgeError, ForgeResult};

/// Items asked for per page, and the most pages read for one list.
const PAGE_SIZE: usize = 100;
const MAX_PAGES: usize = 10;
/// The largest answer read, so a huge diff cannot exhaust memory.
const MAX_BODY_BYTES: u64 = 64 * 1024 * 1024;

pub(crate) struct Http {
    agent: Agent,
    kind: ForgeKind,
    host: String,
    base: String,
    headers: Vec<(&'static str, String)>,
}

/// Percent-encodes `text` for use as one path segment or query value.
pub(crate) fn encode(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for byte in text.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(byte as char);
            }
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}

impl Http {
    pub fn new(
        kind: ForgeKind,
        host: &str,
        base: &str,
        headers: Vec<(&'static str, String)>,
    ) -> Self {
        let agent = Agent::config_builder()
            .timeout_global(Some(Duration::from_secs(30)))
            // Statuses are read here, so the forge's own message can be shown.
            .http_status_as_error(false)
            .user_agent("mergeline")
            .build()
            .into();
        Self {
            agent,
            kind,
            host: host.to_string(),
            base: base.trim_end_matches('/').to_string(),
            headers,
        }
    }

    /// Sends one request and returns the body of a successful answer.
    fn send(
        &self,
        method: &str,
        path: &str,
        accept: Option<&str>,
        body: Option<&Value>,
    ) -> ForgeResult<String> {
        let url = format!("{}/{}", self.base, path.trim_start_matches('/'));
        let network = |err: ureq::Error| ForgeError::Network {
            host: self.host.clone(),
            detail: err.to_string(),
        };
        let response = match method {
            "GET" => {
                let mut request = self.agent.get(&url);
                // One Accept header: the caller's choice replaces the default.
                for (name, value) in &self.headers {
                    if accept.is_none() || *name != "Accept" {
                        request = request.header(*name, value);
                    }
                }
                if let Some(accept) = accept {
                    request = request.header("Accept", accept);
                }
                request.call()
            }
            _ => {
                let mut request = match method {
                    "PUT" => self.agent.put(&url),
                    _ => self.agent.post(&url),
                };
                for (name, value) in &self.headers {
                    request = request.header(*name, value);
                }
                match body {
                    Some(body) => request.send_json(body),
                    None => request.send_empty(),
                }
            }
        };
        let mut response = response.map_err(network)?;
        let status = response.status().as_u16();
        let text = response
            .body_mut()
            .with_config()
            .limit(MAX_BODY_BYTES)
            .read_to_string()
            .map_err(network)?;
        match status {
            200..=299 => Ok(text),
            401 => Err(ForgeError::Unauthorized {
                kind: self.kind,
                host: self.host.clone(),
            }),
            _ => Err(ForgeError::Api {
                status,
                message: error_message(&text),
            }),
        }
    }

    fn decode<T: DeserializeOwned>(text: &str) -> ForgeResult<T> {
        serde_json::from_str(text).map_err(|err| ForgeError::Unexpected {
            detail: err.to_string(),
        })
    }

    pub fn get<T: DeserializeOwned>(&self, path: &str) -> ForgeResult<T> {
        Self::decode(&self.send("GET", path, None, None)?)
    }

    /// Reads a list page by page until a short page ends it.
    pub fn get_all<T: DeserializeOwned>(&self, path: &str) -> ForgeResult<Vec<T>> {
        let joiner = if path.contains('?') { '&' } else { '?' };
        let mut items = Vec::new();
        for page in 1..=MAX_PAGES {
            let text = self.send(
                "GET",
                &format!("{path}{joiner}per_page={PAGE_SIZE}&page={page}"),
                None,
                None,
            )?;
            let batch: Vec<T> = Self::decode(&text)?;
            let last = batch.len() < PAGE_SIZE;
            items.extend(batch);
            if last {
                break;
            }
        }
        Ok(items)
    }

    pub fn get_text(&self, path: &str, accept: &str) -> ForgeResult<String> {
        self.send("GET", path, Some(accept), None)
    }

    /// Posts `body` (or nothing) and ignores what comes back.
    pub fn post(&self, path: &str, body: Option<&Value>) -> ForgeResult<()> {
        self.send("POST", path, None, body).map(drop)
    }

    pub fn put(&self, path: &str, body: &Value) -> ForgeResult<()> {
        self.send("PUT", path, None, Some(body)).map(drop)
    }
}

/// The explanation inside a forge's error answer. GitHub uses `message`;
/// GitLab uses `message` or `error`, and sometimes nests a list or object.
fn error_message(body: &str) -> String {
    let Ok(value) = serde_json::from_str::<Value>(body) else {
        return String::new();
    };
    let field = value.get("message").or_else(|| value.get("error"));
    match field {
        Some(Value::String(text)) => text.clone(),
        Some(Value::Array(items)) => items
            .iter()
            .map(|item| {
                item.as_str()
                    .map_or_else(|| item.to_string(), str::to_string)
            })
            .collect::<Vec<_>>()
            .join("; "),
        Some(other) => other.to_string(),
        None => String::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encoding_keeps_unreserved_characters_only() {
        assert_eq!(encode("group/sub group/app"), "group%2Fsub%20group%2Fapp");
        assert_eq!(encode("is:pr involves:@me"), "is%3Apr%20involves%3A%40me");
        assert_eq!(encode("a-b_c.d~e"), "a-b_c.d~e");
        assert_eq!(encode("café"), "caf%C3%A9");
    }

    #[test]
    fn error_messages_come_out_of_each_forges_shape() {
        assert_eq!(error_message(r#"{"message":"Not Found"}"#), "Not Found");
        assert_eq!(
            error_message(r#"{"error":"insufficient_scope"}"#),
            "insufficient_scope"
        );
        assert_eq!(
            error_message(r#"{"message":["first","second"]}"#),
            "first; second"
        );
        assert_eq!(
            error_message(r#"{"message":{"base":["nope"]}}"#),
            r#"{"base":["nope"]}"#
        );
        assert_eq!(error_message("<html>bad gateway</html>"), "");
    }
}
