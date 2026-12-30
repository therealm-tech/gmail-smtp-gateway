mod authorize;
mod cli;
mod gmail;
mod message;
mod smtp;
mod tls;

use std::{error::Error, io::IsTerminal, process::ExitCode, sync::Arc};

use clap::Parser;
use tokio::{
    io::{AsyncBufReadExt, BufReader},
    net::{TcpListener, TcpStream},
};
use tokio_util::sync::CancellationToken;
use tracing::{error, info};

use crate::{
    cli::{BindArgs, Cli, Command, LogArgs, LogFormat, ServeArgs},
    gmail::Gmail,
    smtp::Settings,
};

#[tokio::main]
async fn main() -> ExitCode {
    let cli = Cli::parse();
    if let Err(error) = init_logs(&cli.log) {
        eprintln!("error: invalid log filter: {error}");
        return ExitCode::FAILURE;
    }
    let result = match cli.command {
        Command::Serve(args) => serve(args).await,
        Command::Authorize(args) => authorize::run(&args).await,
        Command::Healthcheck(args) => healthcheck(&args).await,
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            error!(error, "failed");
            ExitCode::FAILURE
        }
    }
}

fn init_logs(args: &LogArgs) -> Result<(), tracing_subscriber::filter::ParseError> {
    let logs = tracing_subscriber::fmt()
        .with_env_filter(tracing_subscriber::EnvFilter::try_new(&args.filter)?)
        .with_ansi(std::io::stderr().is_terminal())
        .with_writer(std::io::stderr);
    match args.format {
        LogFormat::Text => logs.init(),
        LogFormat::Json => logs.json().init(),
    }
    Ok(())
}

async fn serve(args: ServeArgs) -> Result<(), Box<dyn Error>> {
    let tls = args.tls.files()?;
    if let Some(files) = &tls {
        files.acceptor()?;
    }
    let gmail = Gmail::new(
        args.http.client()?,
        args.google,
        args.google_refresh_token_file,
    );
    // Keeps serving when Google refuses the token: the files are read again at
    // each attempt, so a replaced token works without a restart.
    match gmail.check().await {
        Ok(()) => info!("Google accepts the refresh token"),
        Err(error) => error!(%error, "no message can be sent"),
    }
    let settings = Settings {
        allowed_senders: args
            .allowed_senders
            .iter()
            .map(|sender| sender.to_ascii_lowercase())
            .collect(),
        max_message_size: args.max_message_size,
        max_connections: args.max_connections,
        idle_timeout: args.idle_timeout.into(),
        shutdown_timeout: args.shutdown_timeout.into(),
    };
    let listener = TcpListener::bind(args.bind.addr).await?;
    info!(addr = %args.bind.addr, starttls = tls.is_some(), "listening");
    let shutdown = CancellationToken::new();
    tokio::spawn({
        let shutdown = shutdown.clone();
        async move {
            shutdown_signal().await;
            info!("shutting down");
            shutdown.cancel();
        }
    });
    smtp::serve(
        listener,
        Arc::new(settings),
        tls.map(Arc::new),
        Arc::new(gmail),
        shutdown,
    )
    .await;
    Ok(())
}

async fn healthcheck(args: &BindArgs) -> Result<(), Box<dyn Error>> {
    let stream = TcpStream::connect(("127.0.0.1", args.addr.port())).await?;
    let mut greeting = String::new();
    BufReader::new(stream).read_line(&mut greeting).await?;
    if greeting.starts_with("220 ") {
        Ok(())
    } else {
        Err(format!("unexpected greeting: {greeting:?}").into())
    }
}

async fn shutdown_signal() {
    use tokio::signal::unix::{SignalKind, signal};
    let mut interrupt = signal(SignalKind::interrupt()).expect("SIGINT handler");
    let mut terminate = signal(SignalKind::terminate()).expect("SIGTERM handler");
    tokio::select! {
        _ = interrupt.recv() => {}
        _ = terminate.recv() => {}
    }
}
