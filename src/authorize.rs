use std::{
    error::Error,
    io::{IsTerminal, Write},
    time::Duration,
};

use base64::{Engine, prelude::BASE64_URL_SAFE_NO_PAD};
use reqwest::Url;
use secrecy::{ExposeSecret, SecretString};
use serde::Deserialize;
use sha2::{Digest, Sha256};
use subtle::ConstantTimeEq;
use tokio::{
    io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader},
    net::{TcpListener, TcpStream},
    time::timeout,
};
use tracing::debug;

use crate::{
    cli::AuthorizeArgs,
    gmail::{TOKEN_URL, failure, read_secret},
};

const CONSENT_URL: &str = "https://accounts.google.com/o/oauth2/v2/auth";
const SCOPE: &str = "https://www.googleapis.com/auth/gmail.send";
const PATIENCE: Duration = Duration::from_mins(10);

#[derive(Deserialize)]
struct Grant {
    refresh_token: SecretString,
}

pub async fn run(args: &AuthorizeArgs) -> Result<(), Box<dyn Error>> {
    if std::io::stdout().is_terminal() {
        return Err("stdout is a terminal, which would show the token: pipe it to a secret store or redirect it to a file".into());
    }
    let client = args.http.client()?;
    let client_secret = read_secret(&args.google.client_secret_file).await?;
    let listener = TcpListener::bind(("127.0.0.1", 0)).await?;
    let redirect = format!("http://127.0.0.1:{}", listener.local_addr()?.port());
    let state = random()?;
    let verifier = random()?;
    let consent = consent_url(&args.google.client_id, &redirect, &state, &verifier);
    eprintln!(
        "Open this page, signed in with the account that will send the messages:\n\n{consent}\n"
    );

    let code = timeout(PATIENCE, wait_for_code(&listener, &state)).await??;
    let response = client
        .post(TOKEN_URL)
        .form(&[
            ("grant_type", "authorization_code"),
            ("client_id", &args.google.client_id),
            ("client_secret", client_secret.expose_secret()),
            ("redirect_uri", &redirect),
            ("code_verifier", &verifier),
            ("code", code.expose_secret()),
        ])
        .send()
        .await?;
    if !response.status().is_success() {
        return Err(format!("Google refused the code: {}", failure(response).await).into());
    }
    let grant: Grant = response.json().await?;
    let mut stdout = std::io::stdout();
    stdout.write_all(grant.refresh_token.expose_secret().as_bytes())?;
    stdout.flush()?;
    eprintln!("Done: the refresh token is on stdout.");
    Ok(())
}

fn random() -> Result<String, getrandom::Error> {
    let mut bytes = [0; 32];
    getrandom::fill(&mut bytes)?;
    Ok(BASE64_URL_SAFE_NO_PAD.encode(bytes))
}

fn consent_url(client_id: &str, redirect: &str, state: &str, verifier: &str) -> Url {
    let challenge = BASE64_URL_SAFE_NO_PAD.encode(Sha256::digest(verifier));
    Url::parse_with_params(
        CONSENT_URL,
        [
            ("response_type", "code"),
            ("client_id", client_id),
            ("redirect_uri", redirect),
            ("scope", SCOPE),
            ("state", state),
            ("code_challenge", &challenge),
            ("code_challenge_method", "S256"),
            ("access_type", "offline"),
            // Google gives no refresh token to an account that already consented otherwise.
            ("prompt", "consent"),
        ],
    )
    .expect("a valid constant URL")
}

/// Skips what a browser asks for on its own, such as a favicon.
async fn wait_for_code(
    listener: &TcpListener,
    state: &str,
) -> Result<SecretString, Box<dyn Error>> {
    loop {
        let (mut stream, _) = listener.accept().await?;
        let Ok(Ok(request)) = timeout(Duration::from_secs(5), read_request(&mut stream)).await
        else {
            continue;
        };
        let Some(result) = code_from(&request, state) else {
            debug!("ignored a request");
            continue;
        };
        let text = match &result {
            Ok(_) => "Authorized. You can close this page.",
            Err(_) => "Not authorized. The terminal says why.",
        };
        let response = format!(
            "HTTP/1.1 200 OK\r\nContent-Type: text/plain\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{text}",
            text.len()
        );
        // The code is there, whether or not the browser gets its page.
        let _ = stream.write_all(response.as_bytes()).await;
        return result.map_err(Into::into);
    }
}

async fn read_request(stream: &mut TcpStream) -> std::io::Result<String> {
    let mut line = String::new();
    BufReader::new(stream.take(8192))
        .read_line(&mut line)
        .await?;
    Ok(line)
}

/// `None` unless the request line carries the expected state.
fn code_from(request: &str, state: &str) -> Option<Result<SecretString, String>> {
    let target = request.strip_prefix("GET ")?.split(' ').next()?;
    let url = Url::parse("http://127.0.0.1").ok()?.join(target).ok()?;
    let parameter = |name| {
        url.query_pairs()
            .find(|(key, _)| key == name)
            .map(|(_, value)| value.into_owned())
    };
    if !bool::from(parameter("state")?.as_bytes().ct_eq(state.as_bytes())) {
        return None;
    }
    match (parameter("code"), parameter("error")) {
        (Some(code), _) => Some(Ok(code.into())),
        (None, Some(error)) => Some(Err(format!("Google answered {error}"))),
        (None, None) => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_code_of_a_redirection_with_the_expected_state() {
        let result = code_from("GET /?state=abc&code=4%2F0x&scope=s HTTP/1.1\r\n", "abc");

        assert_eq!(result.unwrap().unwrap().expose_secret(), "4/0x");
    }

    #[test]
    fn reports_a_refused_consent() {
        let result = code_from("GET /?state=abc&error=access_denied HTTP/1.1\r\n", "abc");

        assert_eq!(
            result.unwrap().unwrap_err(),
            "Google answered access_denied"
        );
    }

    #[test]
    fn ignores_requests_without_the_expected_state() {
        for request in [
            "GET /favicon.ico HTTP/1.1\r\n",
            "GET /?code=x HTTP/1.1\r\n",
            "GET /?state=other&code=x HTTP/1.1\r\n",
            "POST /?state=abc&code=x HTTP/1.1\r\n",
        ] {
            let result = code_from(request, "abc");

            assert!(result.is_none(), "{request}");
        }
    }

    #[test]
    fn asks_for_the_send_only_scope() {
        let url = consent_url("client", "http://127.0.0.1:1", "state", "verifier");

        let scope = url.query_pairs().find(|(key, _)| key == "scope").unwrap().1;

        assert_eq!(scope, "https://www.googleapis.com/auth/gmail.send");
    }
}
