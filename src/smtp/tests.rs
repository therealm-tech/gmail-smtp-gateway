use std::{path::PathBuf, sync::Arc, time::Duration};

use rcgen::{CertifiedKey, generate_simple_self_signed};
use tempfile::TempDir;
use tokio::{
    io::{AsyncBufReadExt, AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt, BufStream},
    net::{TcpListener, TcpStream},
    sync::Notify,
    task::JoinHandle,
    time::timeout,
};
use tokio_rustls::{
    TlsConnector,
    rustls::{ClientConfig, RootCertStore, crypto::aws_lc_rs, pki_types::ServerName},
};
use tokio_util::sync::CancellationToken;

use super::{Settings, serve};
use crate::{
    gmail::{Mailer, MockMailer, SendError},
    tls::TlsFiles,
};

const MESSAGE: &str = "From: lab@example.com\r\nTo: a@example.org\r\n\r\nhi\r\n";
const HELLO: &str = "EHLO client\r\n";
const ENVELOPE: &str = "MAIL FROM:<lab@example.com>\r\nRCPT TO:<a@example.org>\r\nDATA\r\n";

struct Server {
    addr: std::net::SocketAddr,
    shutdown: CancellationToken,
    task: JoinHandle<()>,
}

impl Server {
    async fn start(mailer: impl Mailer, tls: Option<TlsFiles>) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let shutdown = CancellationToken::new();
        let settings = Settings {
            allowed_senders: vec!["lab@example.com".into()],
            max_message_size: 200,
            max_connections: 2,
            idle_timeout: Duration::from_secs(5),
            shutdown_timeout: Duration::from_secs(5),
        };
        let task = tokio::spawn(serve(
            listener,
            Arc::new(settings),
            tls.map(Arc::new),
            Arc::new(mailer),
            shutdown.clone(),
        ));
        Self {
            addr,
            shutdown,
            task,
        }
    }

    async fn connect(&self) -> Client<TcpStream> {
        let mut client = Client(BufStream::new(TcpStream::connect(self.addr).await.unwrap()));
        assert_eq!(client.reply().await, "220");
        client
    }
}

struct Client<S>(BufStream<S>);

impl<S: AsyncRead + AsyncWrite + Unpin> Client<S> {
    /// Sends `text` and returns the code of the last reply it gets.
    async fn send(&mut self, text: &str) -> String {
        self.write(text).await;
        let mut code = String::new();
        for _ in 0..text.matches("\r\n").count() {
            code = self.reply().await;
        }
        code
    }

    async fn send_message(&mut self, message: &str) -> String {
        self.write(&format!("{message}.\r\n")).await;
        self.reply().await
    }

    async fn write(&mut self, text: &str) {
        self.0.write_all(text.as_bytes()).await.unwrap();
        self.0.flush().await.unwrap();
    }

    async fn reply(&mut self) -> String {
        loop {
            let mut line = String::new();
            timeout(Duration::from_secs(5), self.0.read_line(&mut line))
                .await
                .expect("a reply")
                .unwrap();
            if line.as_bytes().get(3) != Some(&b'-') {
                return line.chars().take(3).collect();
            }
        }
    }
}

struct Certificate {
    dir: TempDir,
    connector: TlsConnector,
}

impl Certificate {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let CertifiedKey { cert, signing_key } =
            generate_simple_self_signed(["gateway.test".into()]).unwrap();
        std::fs::write(dir.path().join("tls.crt"), cert.pem()).unwrap();
        std::fs::write(dir.path().join("tls.key"), signing_key.serialize_pem()).unwrap();
        let mut roots = RootCertStore::empty();
        roots.add(cert.der().clone()).unwrap();
        let config = ClientConfig::builder_with_provider(Arc::new(aws_lc_rs::default_provider()))
            .with_safe_default_protocol_versions()
            .unwrap()
            .with_root_certificates(roots)
            .with_no_client_auth();
        Self {
            dir,
            connector: TlsConnector::from(Arc::new(config)),
        }
    }

    fn files(&self) -> TlsFiles {
        let path = |name: &str| -> PathBuf { self.dir.path().join(name) };
        TlsFiles {
            cert: path("tls.crt"),
            key: path("tls.key"),
        }
    }
}

fn mailer_expecting(message: &'static str) -> MockMailer {
    let mut mailer = MockMailer::new();
    mailer
        .expect_send()
        .withf(move |sent| sent == message.as_bytes())
        .times(1)
        .returning(|_| Box::pin(async { Ok("42".into()) }));
    mailer
}

fn mailer_failing(error: fn(String) -> SendError) -> MockMailer {
    let mut mailer = MockMailer::new();
    mailer
        .expect_send()
        .returning(move |_| Box::pin(async move { Err(error("reason".into())) }));
    mailer
}

#[tokio::test]
async fn hands_a_received_message_to_the_mailer() {
    let server = Server::start(mailer_expecting(MESSAGE), None).await;
    let mut client = server.connect().await;
    client.send(HELLO).await;
    assert_eq!(client.send(ENVELOPE).await, "354");

    let result = client.send_message(MESSAGE).await;

    assert_eq!(result, "250");
}

#[tokio::test]
async fn hands_over_a_message_received_after_starttls() {
    let certificate = Certificate::new();
    let server = Server::start(mailer_expecting(MESSAGE), Some(certificate.files())).await;
    let mut client = server.connect().await;
    client.send(HELLO).await;
    assert_eq!(client.send("STARTTLS\r\n").await, "220");
    let name = ServerName::try_from("gateway.test").unwrap();
    let stream = certificate
        .connector
        .connect(name, client.0.into_inner())
        .await
        .unwrap();
    let mut client = Client(BufStream::new(stream));
    client.send(HELLO).await;
    assert_eq!(client.send(ENVELOPE).await, "354");

    let result = client.send_message(MESSAGE).await;

    assert_eq!(result, "250");
}

#[tokio::test]
async fn refuses_a_message_before_starttls() {
    let certificate = Certificate::new();
    let server = Server::start(MockMailer::new(), Some(certificate.files())).await;
    let mut client = server.connect().await;
    client.send(HELLO).await;

    let result = client.send("MAIL FROM:<lab@example.com>\r\n").await;

    assert_eq!(result, "530");
}

#[tokio::test]
async fn refuses_commands_slipped_in_after_starttls() {
    let certificate = Certificate::new();
    let server = Server::start(MockMailer::new(), Some(certificate.files())).await;
    let mut client = server.connect().await;
    client.send(HELLO).await;
    client.write("STARTTLS\r\nRSET\r\n").await;

    let result = client.reply().await;

    assert_eq!(result, "501");
}

#[tokio::test]
async fn refuses_a_forbidden_sender_without_calling_the_mailer() {
    let server = Server::start(MockMailer::new(), None).await;
    let mut client = server.connect().await;
    client.send(HELLO).await;
    client.send(ENVELOPE).await;

    let result = client
        .send_message("From: ceo@example.com\r\nTo: a@example.org\r\n\r\nhi\r\n")
        .await;

    assert_eq!(result, "554");
}

#[tokio::test]
async fn tells_the_client_whether_to_try_again() {
    let cases = [
        (SendError::Unavailable as fn(String) -> SendError, "451"),
        (SendError::Rejected, "554"),
    ];
    for (error, expected) in cases {
        let server = Server::start(mailer_failing(error), None).await;
        let mut client = server.connect().await;
        client.send(HELLO).await;
        client.send(ENVELOPE).await;

        let result = client.send_message(MESSAGE).await;

        assert_eq!(result, expected);
    }
}

#[tokio::test]
async fn refuses_a_message_over_the_limit() {
    let server = Server::start(MockMailer::new(), None).await;
    let mut client = server.connect().await;
    client.send(HELLO).await;
    client.send(ENVELOPE).await;

    let result = client
        .send_message(&format!("{MESSAGE}{}\r\n", "x".repeat(200)))
        .await;

    assert_eq!(result, "552");
}

#[tokio::test]
async fn refuses_commands_out_of_order() {
    for (commands, expected) in [
        ("MAIL FROM:<lab@example.com>\r\n", "503"),
        ("EHLO client\r\nRCPT TO:<a@example.org>\r\n", "503"),
        ("EHLO client\r\nMAIL FROM:<>\r\nDATA\r\n", "503"),
        ("EHLO client\r\nMAIL FROM:<>\r\nMAIL FROM:<>\r\n", "503"),
        ("EHLO client\r\nSTARTTLS\r\n", "503"),
        ("EHLO client\r\nMAIL FROM:<> SIZE=201\r\n", "552"),
    ] {
        let server = Server::start(MockMailer::new(), None).await;
        let mut client = server.connect().await;

        let result = client.send(commands).await;

        assert_eq!(result, expected, "{commands:?}");
    }
}

#[tokio::test]
async fn hangs_up_on_an_endless_line() {
    let server = Server::start(MockMailer::new(), None).await;
    let mut client = server.connect().await;
    client.write(&"x".repeat(2049)).await;

    let result = client.reply().await;

    assert_eq!(result, "500");
    assert_eq!(client.0.read(&mut [0; 1]).await.unwrap_or(0), 0);
}

#[tokio::test]
async fn dismisses_an_idle_client_on_shutdown() {
    let server = Server::start(MockMailer::new(), None).await;
    let mut client = server.connect().await;

    server.shutdown.cancel();

    assert_eq!(client.reply().await, "421");
    server.task.await.unwrap();
}

#[tokio::test]
async fn finishes_the_message_being_sent_on_shutdown() {
    let (sending, finish) = (Arc::new(Notify::new()), Arc::new(Notify::new()));
    let mut mailer = MockMailer::new();
    mailer.expect_send().returning({
        let (sending, finish) = (sending.clone(), finish.clone());
        move |_| {
            let (sending, finish) = (sending.clone(), finish.clone());
            Box::pin(async move {
                sending.notify_one();
                finish.notified().await;
                Ok("42".into())
            })
        }
    });
    let server = Server::start(mailer, None).await;
    let mut client = server.connect().await;
    client.send(HELLO).await;
    client.send(ENVELOPE).await;
    client.write(&format!("{MESSAGE}.\r\n")).await;
    sending.notified().await;

    server.shutdown.cancel();
    finish.notify_one();

    assert_eq!(client.reply().await, "250");
    server.task.await.unwrap();
}
