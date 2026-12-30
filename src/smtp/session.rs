use std::{io, time::Duration};

use tokio::{
    io::{AsyncBufReadExt, AsyncRead, AsyncWrite, AsyncWriteExt, BufReader},
    time::timeout,
};
use tokio_util::sync::CancellationToken;
use tracing::{debug, error, info, warn};

use super::{
    Settings,
    command::{Command, CommandError},
    data::{DataDecoder, DataError},
};
use crate::{
    gmail::{Mailer, SendError},
    message,
    tls::TlsFiles,
};

const NAME: &str = "gmail-smtp-gateway";
const MAX_LINE: usize = 2048;
const MAX_RECIPIENTS: usize = 100;

/// Serves one connection, over TLS from the client's STARTTLS on.
pub async fn run(
    stream: impl AsyncRead + AsyncWrite + Unpin,
    settings: &Settings,
    tls: Option<&TlsFiles>,
    mailer: &impl Mailer,
    shutdown: &CancellationToken,
) -> io::Result<()> {
    let mut session = Session {
        stream: BufReader::new(stream),
        settings,
        mailer,
        shutdown,
        starttls: tls.is_some(),
        greeted: false,
        transaction: None,
    };
    session.reply(&format!("220 {NAME} ESMTP")).await?;
    let (Next::StartTls, Some(tls)) = (session.serve().await?, tls) else {
        return Ok(());
    };
    let acceptor = tls.acceptor().map_err(io::Error::other)?;
    let handshake = acceptor.accept(session.stream.into_inner());
    let stream = timeout(settings.idle_timeout, handshake).await??;
    debug!("connection encrypted");
    Session {
        stream: BufReader::new(stream),
        settings,
        mailer,
        shutdown,
        starttls: false,
        greeted: false,
        transaction: None,
    }
    .serve()
    .await
    .map(drop)
}

enum Next {
    Close,
    StartTls,
}

struct Session<'a, S, M> {
    stream: BufReader<S>,
    settings: &'a Settings,
    mailer: &'a M,
    shutdown: &'a CancellationToken,
    /// STARTTLS is offered, and nothing is accepted before it.
    starttls: bool,
    greeted: bool,
    /// The recipients so far, once MAIL has opened a transaction.
    transaction: Option<Vec<String>>,
}

impl<S: AsyncRead + AsyncWrite + Unpin, M: Mailer> Session<'_, S, M> {
    async fn serve(&mut self) -> io::Result<Next> {
        loop {
            let shutdown = self.shutdown;
            let line = tokio::select! {
                biased;
                () = shutdown.cancelled(), if self.transaction.is_none() => {
                    self.reply("421 4.3.2 shutting down").await?;
                    return Ok(Next::Close);
                }
                line = self.read_line() => line?,
            };
            let Some(line) = line else {
                return Ok(Next::Close);
            };
            let command = match Command::parse(&line) {
                Ok(command) => command,
                Err(error) => {
                    debug!(?error, "refused a command");
                    self.reply(match error {
                        CommandError::Unknown => "500 5.5.1 unknown command",
                        CommandError::Syntax => "501 5.5.4 syntax error",
                        CommandError::UnsupportedParameter => "555 5.5.4 unsupported parameter",
                    })
                    .await?;
                    continue;
                }
            };
            debug!(?command, "received");
            match command {
                Command::Hello { extended } => self.hello(extended).await?,
                Command::Noop => self.reply("250 2.0.0 ok").await?,
                Command::Reset => {
                    self.transaction = None;
                    self.reply("250 2.0.0 ok").await?;
                }
                Command::Quit => {
                    self.reply("221 2.0.0 bye").await?;
                    return Ok(Next::Close);
                }
                Command::StartTls if self.starttls => {
                    // Read before the handshake, so anyone on the path could have
                    // slipped it in: it must not run as part of the encrypted session.
                    if !self.stream.buffer().is_empty() {
                        self.reply("501 5.5.1 no command may follow STARTTLS")
                            .await?;
                        return Ok(Next::Close);
                    }
                    self.reply("220 2.0.0 go ahead").await?;
                    return Ok(Next::StartTls);
                }
                Command::StartTls => self.reply("503 5.5.1 STARTTLS not available").await?,
                _ if self.starttls => self.reply("530 5.7.0 use STARTTLS first").await?,
                _ if !self.greeted => self.reply("503 5.5.1 send EHLO first").await?,
                Command::Mail { size } => self.mail(size).await?,
                Command::Recipient(address) => self.recipient(address).await?,
                Command::Data => self.data().await?,
            }
        }
    }

    async fn hello(&mut self, extended: bool) -> io::Result<()> {
        self.greeted = true;
        self.transaction = None;
        if !extended {
            return self.reply(&format!("250 {NAME}")).await;
        }
        let starttls = if self.starttls {
            "250-STARTTLS\r\n"
        } else {
            ""
        };
        let size = self.settings.max_message_size;
        self.reply(&format!(
            "250-{NAME}\r\n{starttls}250-8BITMIME\r\n250-ENHANCEDSTATUSCODES\r\n250 SIZE {size}"
        ))
        .await
    }

    async fn mail(&mut self, size: Option<usize>) -> io::Result<()> {
        if self.transaction.is_some() {
            return self.reply("503 5.5.1 a transaction is already open").await;
        }
        if size.is_some_and(|size| size > self.settings.max_message_size) {
            return self.reply("552 5.3.4 message too large").await;
        }
        self.transaction = Some(Vec::new());
        self.reply("250 2.1.0 ok").await
    }

    async fn recipient(&mut self, address: String) -> io::Result<()> {
        let reply = match &mut self.transaction {
            None => "503 5.5.1 send MAIL first",
            Some(recipients) if recipients.len() >= MAX_RECIPIENTS => {
                "452 4.5.3 too many recipients"
            }
            Some(recipients) => {
                recipients.push(address);
                "250 2.1.5 ok"
            }
        };
        self.reply(reply).await
    }

    async fn data(&mut self) -> io::Result<()> {
        let recipients = match &self.transaction {
            Some(recipients) if !recipients.is_empty() => recipients.clone(),
            _ => return self.reply("503 5.5.1 send MAIL and RCPT first").await,
        };
        self.reply("354 end with <CRLF>.<CRLF>").await?;
        let message = self.read_message().await?;
        // Kept open until here, so a shutdown waits for the message.
        let reply = match message {
            Ok(message) => self.send(message, &recipients).await,
            Err(DataError::TooLarge) => "552 5.3.4 message too large".into(),
            Err(DataError::BareNewline) => "554 5.6.0 lines must end with CRLF".into(),
        };
        self.reply(&reply).await?;
        self.transaction = None;
        Ok(())
    }

    async fn send(&self, message: Vec<u8>, recipients: &[String]) -> String {
        let message = match message::prepare(message, recipients, &self.settings.allowed_senders) {
            Ok(message) => message,
            Err(error) => {
                warn!(%error, ?recipients, "refused a message");
                return format!("554 5.7.1 {}", printable(&error.to_string()));
            }
        };
        match self.mailer.send(message).await {
            Ok(id) => {
                info!(id, ?recipients, "message sent");
                format!("250 2.0.0 sent as {}", printable(&id))
            }
            Err(error @ SendError::Rejected(_)) => {
                error!(%error, ?recipients, "message lost");
                "554 5.0.0 Gmail refused the message".into()
            }
            Err(error @ SendError::Unavailable(_)) => {
                error!(%error, ?recipients, "message not sent");
                "451 4.3.0 cannot send the message: try again later".into()
            }
        }
    }

    /// `None` when the client is gone.
    async fn read_line(&mut self) -> io::Result<Option<String>> {
        let mut line = Vec::new();
        loop {
            let bytes = fill(&mut self.stream, self.settings.idle_timeout).await?;
            if bytes.is_empty() {
                return Ok(None);
            }
            let end = bytes.iter().position(|&byte| byte == b'\n');
            let taken = end.map_or(bytes.len(), |end| end + 1);
            line.extend_from_slice(&bytes[..taken]);
            self.stream.consume(taken);
            if line.len() > MAX_LINE {
                self.reply("500 5.5.2 line too long").await?;
                return Ok(None);
            }
            if end.is_some() {
                let line = line.strip_suffix(b"\r\n").unwrap_or(&line);
                return Ok(Some(String::from_utf8_lossy(line).into_owned()));
            }
        }
    }

    async fn read_message(&mut self) -> io::Result<Result<Vec<u8>, DataError>> {
        let mut decoder = DataDecoder::new(self.settings.max_message_size);
        loop {
            let bytes = fill(&mut self.stream, self.settings.idle_timeout).await?;
            if bytes.is_empty() {
                return Err(io::ErrorKind::UnexpectedEof.into());
            }
            let (taken, done) = decoder.feed(bytes);
            self.stream.consume(taken);
            if done {
                return Ok(decoder.finish());
            }
        }
    }

    async fn reply(&mut self, reply: &str) -> io::Result<()> {
        let write = async {
            self.stream
                .write_all(format!("{reply}\r\n").as_bytes())
                .await?;
            self.stream.flush().await
        };
        timeout(self.settings.idle_timeout, write).await?
    }
}

async fn fill<S: AsyncRead + AsyncWrite + Unpin>(
    stream: &mut BufReader<S>,
    idle_timeout: Duration,
) -> io::Result<&[u8]> {
    timeout(idle_timeout, stream.fill_buf()).await?
}

/// Keeps text that comes from outside on its reply line.
fn printable(text: &str) -> String {
    text.chars()
        .filter(|character| matches!(character, ' '..='~'))
        .take(300)
        .collect()
}
