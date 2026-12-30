use std::{
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

use reqwest::{Client, StatusCode, header::CONTENT_TYPE};
use secrecy::{ExposeSecret, SecretString};
use serde::Deserialize;
use tokio::sync::Mutex;
use tracing::debug;

use crate::cli::GoogleArgs;

pub const TOKEN_URL: &str = "https://oauth2.googleapis.com/token";
const SEND_URL: &str =
    "https://gmail.googleapis.com/upload/gmail/v1/users/me/messages/send?uploadType=media";
/// Renews an access token this long before it expires.
const EXPIRY_MARGIN: Duration = Duration::from_mins(1);

#[derive(Debug, thiserror::Error)]
pub enum SendError {
    /// Sending the same message again fails the same way.
    #[error("Gmail refused the message: {0}")]
    Rejected(String),
    #[error("{0}")]
    Unavailable(String),
}

impl From<reqwest::Error> for SendError {
    fn from(error: reqwest::Error) -> Self {
        Self::Unavailable(describe(&error))
    }
}

#[cfg_attr(test, mockall::automock)]
pub trait Mailer: Send + Sync + 'static {
    /// Sends an RFC 5322 message to its header recipients, and returns its Gmail ID.
    fn send(&self, message: Vec<u8>) -> impl Future<Output = Result<String, SendError>> + Send;
}

pub struct Gmail {
    client: Client,
    google: GoogleArgs,
    refresh_token_file: PathBuf,
    token_url: String,
    send_url: String,
    token: Mutex<Option<AccessToken>>,
}

struct AccessToken {
    value: SecretString,
    renew_at: Instant,
}

#[derive(Deserialize)]
struct TokenResponse {
    access_token: SecretString,
    expires_in: u64,
}

#[derive(Deserialize)]
struct SentMessage {
    id: String,
}

impl Gmail {
    pub fn new(client: Client, google: GoogleArgs, refresh_token_file: PathBuf) -> Self {
        Self {
            client,
            google,
            refresh_token_file,
            token_url: TOKEN_URL.into(),
            send_url: SEND_URL.into(),
            token: Mutex::new(None),
        }
    }

    pub async fn check(&self) -> Result<(), SendError> {
        self.access_token().await.map(drop)
    }

    async fn access_token(&self) -> Result<SecretString, SendError> {
        let mut cached = self.token.lock().await;
        if let Some(token) = cached.as_ref().filter(|t| t.renew_at > Instant::now()) {
            return Ok(token.value.clone());
        }
        debug!("asking Google for an access token");
        let client_secret = read_secret(&self.google.client_secret_file).await?;
        let refresh_token = read_secret(&self.refresh_token_file).await?;
        let response = self
            .client
            .post(&self.token_url)
            .form(&[
                ("grant_type", "refresh_token"),
                ("client_id", &self.google.client_id),
                ("client_secret", client_secret.expose_secret()),
                ("refresh_token", refresh_token.expose_secret()),
            ])
            .send()
            .await?;
        if !response.status().is_success() {
            return Err(SendError::Unavailable(format!(
                "Google refused the refresh token: {}",
                failure(response).await
            )));
        }
        let token: TokenResponse = response.json().await?;
        let lifetime = Duration::from_secs(token.expires_in).saturating_sub(EXPIRY_MARGIN);
        debug!(?lifetime, "got an access token");
        *cached = Some(AccessToken {
            value: token.access_token.clone(),
            renew_at: Instant::now() + lifetime,
        });
        Ok(token.access_token)
    }

    async fn post(&self, message: Vec<u8>) -> Result<reqwest::Response, SendError> {
        let token = self.access_token().await?;
        Ok(self
            .client
            .post(&self.send_url)
            .bearer_auth(token.expose_secret())
            .header(CONTENT_TYPE, "message/rfc822")
            .body(message)
            .send()
            .await?)
    }
}

impl Mailer for Gmail {
    async fn send(&self, message: Vec<u8>) -> Result<String, SendError> {
        debug!(size = message.len(), "sending a message to Gmail");
        let mut response = self.post(message.clone()).await?;
        if response.status() == StatusCode::UNAUTHORIZED {
            debug!("Gmail refused the access token: retrying with a new one");
            *self.token.lock().await = None;
            response = self.post(message).await?;
        }
        match response.status() {
            status if status.is_success() => Ok(response.json::<SentMessage>().await?.id),
            StatusCode::BAD_REQUEST | StatusCode::PAYLOAD_TOO_LARGE => {
                Err(SendError::Rejected(failure(response).await))
            }
            _ => Err(SendError::Unavailable(format!(
                "Gmail failed: {}",
                failure(response).await
            ))),
        }
    }
}

pub async fn read_secret(path: &Path) -> Result<SecretString, SendError> {
    let content = tokio::fs::read_to_string(path)
        .await
        .map_err(|error| SendError::Unavailable(format!("{}: {error}", path.display())))?;
    Ok(content.trim().into())
}

/// The status and body of an error response. Google's hold no credential.
pub async fn failure(response: reqwest::Response) -> String {
    let status = response.status();
    let body = response.text().await.unwrap_or_default();
    let body = body.split_whitespace().collect::<Vec<_>>().join(" ");
    format!("{status} {}", body.chars().take(500).collect::<String>())
}

/// `reqwest` leaves the cause of a failure out of its message.
fn describe(error: &reqwest::Error) -> String {
    let mut message = error.to_string();
    let mut source = std::error::Error::source(error);
    while let Some(cause) = source {
        message = format!("{message}: {cause}");
        source = cause.source();
    }
    message
}

#[cfg(test)]
mod tests {
    use tempfile::TempDir;
    use wiremock::{
        Mock, MockServer, ResponseTemplate,
        matchers::{body_string, body_string_contains, header, path},
    };

    use super::*;

    struct Google {
        server: MockServer,
        files: TempDir,
    }

    impl Google {
        async fn start() -> Self {
            let files = tempfile::tempdir().unwrap();
            std::fs::write(files.path().join("secret"), "client-secret\n").unwrap();
            std::fs::write(files.path().join("refresh"), "refresh-1\n").unwrap();
            Self {
                server: MockServer::start().await,
                files,
            }
        }

        fn gmail(&self) -> Gmail {
            Gmail {
                token_url: format!("{}/token", self.server.uri()),
                send_url: format!("{}/send", self.server.uri()),
                ..Gmail::new(
                    Client::new(),
                    GoogleArgs {
                        client_id: "client".into(),
                        client_secret_file: self.files.path().join("secret"),
                    },
                    self.files.path().join("refresh"),
                )
            }
        }

        async fn gives_token(&self, refresh: &str, access: &str, times: u64) {
            Mock::given(path("/token"))
                .and(body_string_contains(format!("refresh_token={refresh}")))
                .respond_with(
                    ResponseTemplate::new(200).set_body_json(
                        serde_json::json!({"access_token": access, "expires_in": 3600}),
                    ),
                )
                .up_to_n_times(times)
                .expect(times)
                .mount(&self.server)
                .await;
        }

        async fn answers_send(&self, access: &str, response: ResponseTemplate) {
            Mock::given(path("/send"))
                .and(header("authorization", format!("Bearer {access}")))
                .and(header("content-type", "message/rfc822"))
                .and(body_string("message"))
                .respond_with(response)
                .mount(&self.server)
                .await;
        }
    }

    #[tokio::test]
    async fn sends_with_one_access_token_for_several_messages() {
        let google = Google::start().await;
        google.gives_token("refresh-1", "access-1", 1).await;
        google
            .answers_send(
                "access-1",
                ResponseTemplate::new(200).set_body_string(r#"{"id":"42"}"#),
            )
            .await;
        let gmail = google.gmail();
        gmail.send(b"message".into()).await.unwrap();

        let result = gmail.send(b"message".into()).await;

        assert_eq!(result.unwrap(), "42");
    }
    #[tokio::test]
    async fn retries_with_a_new_token_when_gmail_refuses_the_cached_one() {
        let google = Google::start().await;
        google.gives_token("refresh-1", "stale", 1).await;
        google.gives_token("refresh-1", "fresh", 1).await;
        google
            .answers_send("stale", ResponseTemplate::new(401))
            .await;
        google
            .answers_send(
                "fresh",
                ResponseTemplate::new(200).set_body_string(r#"{"id":"42"}"#),
            )
            .await;

        let result = google.gmail().send(b"message".into()).await;

        assert_eq!(result.unwrap(), "42");
    }

    #[tokio::test]
    async fn uses_a_replaced_refresh_token_without_a_restart() {
        let google = Google::start().await;
        google.gives_token("refresh-2", "access-2", 1).await;
        let gmail = google.gmail();
        assert!(gmail.check().await.is_err());
        std::fs::write(google.files.path().join("refresh"), "refresh-2").unwrap();

        let result = gmail.check().await;

        assert!(result.is_ok());
    }

    #[tokio::test]
    async fn reports_a_revoked_refresh_token_as_temporary() {
        let google = Google::start().await;
        Mock::given(path("/token"))
            .respond_with(
                ResponseTemplate::new(400).set_body_string(r#"{"error": "invalid_grant"}"#),
            )
            .mount(&google.server)
            .await;

        let result = google.gmail().send(b"message".into()).await;

        assert!(
            matches!(&result, Err(SendError::Unavailable(reason)) if reason.contains("invalid_grant")),
            "{result:?}"
        );
    }

    #[tokio::test]
    async fn tells_a_refused_message_from_a_gmail_failure() {
        for (status, rejected) in [
            (400, true),
            (413, true),
            (403, false),
            (429, false),
            (503, false),
        ] {
            let google = Google::start().await;
            google.gives_token("refresh-1", "access-1", 1).await;
            google
                .answers_send("access-1", ResponseTemplate::new(status))
                .await;

            let result = google.gmail().send(b"message".into()).await;

            assert_eq!(
                matches!(result, Err(SendError::Rejected(_))),
                rejected,
                "{status}: {result:?}"
            );
        }
    }
}
