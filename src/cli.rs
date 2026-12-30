use std::{fmt, net::SocketAddr, path::PathBuf, str::FromStr, time::Duration};

use clap::{Args, Parser, Subcommand, ValueEnum};

use crate::tls::TlsFiles;

/// SMTP server that sends through the Gmail API with a send-only OAuth token
#[derive(Parser)]
#[command(version)]
pub struct Cli {
    #[command(flatten)]
    pub log: LogArgs,
    #[command(subcommand)]
    pub command: Command,
}

#[derive(Subcommand)]
pub enum Command {
    /// Receive messages over SMTP and send them through the Gmail API
    Serve(ServeArgs),
    /// Ask a Google account for a send-only refresh token, and write it to a piped stdout
    Authorize(AuthorizeArgs),
    /// Exit with 0 when the local server greets
    Healthcheck(BindArgs),
}

#[derive(Args)]
pub struct LogArgs {
    /// `tracing` filter directive (e.g. `info`, `gmail_smtp_gateway=debug`)
    ///
    /// Syntax: <https://docs.rs/tracing-subscriber/latest/tracing_subscriber/filter/struct.EnvFilter.html#directives>
    #[arg(long = "log-filter", env = "LOG_FILTER", default_value = "info")]
    pub filter: String,
    /// Log format
    #[arg(long = "log-format", env = "LOG_FORMAT", value_enum, default_value_t = LogFormat::Text)]
    pub format: LogFormat,
}

#[derive(Clone, Copy, ValueEnum)]
pub enum LogFormat {
    Text,
    Json,
}

#[derive(Args)]
pub struct ServeArgs {
    #[command(flatten)]
    pub bind: BindArgs,
    #[command(flatten)]
    pub tls: TlsArgs,
    /// Addresses a message may have in its `From` header, comma-separated
    ///
    /// Gmail replaces any other than the account's address and its "Send mail as" aliases.
    #[arg(long, env = "ALLOWED_SENDERS", value_delimiter = ',', required = true)]
    pub allowed_senders: Vec<String>,
    /// Largest message accepted, in bytes
    #[arg(long, env = "MAX_MESSAGE_SIZE", default_value_t = 5 * 1024 * 1024)]
    pub max_message_size: usize,
    /// Connections served at once; the next ones wait
    #[arg(long, env = "MAX_CONNECTIONS", default_value_t = 16)]
    pub max_connections: usize,
    /// How long a client may stay silent, in seconds
    #[arg(long, env = "IDLE_TIMEOUT", default_value_t = Seconds(60))]
    pub idle_timeout: Seconds,
    /// How long a shutdown waits for the messages being sent, in seconds
    #[arg(long, env = "SHUTDOWN_TIMEOUT", default_value_t = Seconds(25))]
    pub shutdown_timeout: Seconds,
    #[command(flatten)]
    pub google: GoogleArgs,
    /// File holding the refresh token, read each time an access token is needed
    #[arg(long, env = "GOOGLE_REFRESH_TOKEN_FILE")]
    pub google_refresh_token_file: PathBuf,
    #[command(flatten)]
    pub http: HttpArgs,
}

#[derive(Args)]
pub struct AuthorizeArgs {
    #[command(flatten)]
    pub google: GoogleArgs,
    #[command(flatten)]
    pub http: HttpArgs,
}

#[derive(Args)]
pub struct BindArgs {
    /// Address the SMTP server listens on
    #[arg(long = "bind-addr", env = "BIND_ADDR", default_value_t = SocketAddr::from(([0, 0, 0, 0], 2525)))]
    pub addr: SocketAddr,
}

#[derive(Args)]
pub struct GoogleArgs {
    /// ID of the Google OAuth client, of type "Desktop app"
    #[arg(long = "google-client-id", env = "GOOGLE_CLIENT_ID")]
    pub client_id: String,
    /// File holding the secret of the OAuth client, read each time an access token is needed
    #[arg(long = "google-client-secret-file", env = "GOOGLE_CLIENT_SECRET_FILE")]
    pub client_secret_file: PathBuf,
}

#[derive(Args)]
pub struct HttpArgs {
    /// PEM bundle of the certificate authorities to trust on top of the system's
    #[arg(long, env = "CA_CERTS_FILE")]
    pub ca_certs_file: Option<PathBuf>,
}

impl HttpArgs {
    pub fn client(&self) -> Result<reqwest::Client, Box<dyn std::error::Error>> {
        let mut builder = reqwest::Client::builder()
            .https_only(true)
            .timeout(Duration::from_secs(30))
            .redirect(reqwest::redirect::Policy::none());
        if let Some(path) = &self.ca_certs_file {
            let bundle = std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
            builder = builder.tls_certs_merge(reqwest::Certificate::from_pem_bundle(&bundle)?);
        }
        Ok(builder.build()?)
    }
}

#[derive(Args)]
pub struct TlsArgs {
    /// PEM certificate chain for STARTTLS, read again at each handshake
    #[arg(long, env = "TLS_CERT_FILE")]
    pub tls_cert_file: Option<PathBuf>,
    /// PEM private key for STARTTLS, read again at each handshake
    #[arg(long, env = "TLS_KEY_FILE")]
    pub tls_key_file: Option<PathBuf>,
    /// Serve without a certificate, over plaintext only
    #[arg(long, env = "ALLOW_PLAINTEXT")]
    pub allow_plaintext: bool,
}

impl TlsArgs {
    /// Fails unless the certificate and key are both set, or both unset with plaintext allowed.
    pub fn files(&self) -> Result<Option<TlsFiles>, &'static str> {
        match (&self.tls_cert_file, &self.tls_key_file) {
            (Some(cert), Some(key)) => Ok(Some(TlsFiles {
                cert: cert.clone(),
                key: key.clone(),
            })),
            (None, None) if self.allow_plaintext => Ok(None),
            (None, None) => Err("set TLS_CERT_FILE and TLS_KEY_FILE, or ALLOW_PLAINTEXT=true"),
            _ => Err("TLS_CERT_FILE and TLS_KEY_FILE go together"),
        }
    }
}

#[derive(Clone, Copy)]
pub struct Seconds(u64);

impl FromStr for Seconds {
    type Err = std::num::ParseIntError;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        value.parse().map(Self)
    }
}

impl fmt::Display for Seconds {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(f)
    }
}

impl From<Seconds> for Duration {
    fn from(seconds: Seconds) -> Self {
        Self::from_secs(seconds.0)
    }
}
