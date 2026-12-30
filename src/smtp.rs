mod command;
mod data;
mod session;
#[cfg(test)]
mod tests;

use std::{sync::Arc, time::Duration};

use tokio::{net::TcpListener, sync::Semaphore, time::timeout};
use tokio_util::{sync::CancellationToken, task::TaskTracker};
use tracing::{Instrument, debug, info_span, warn};

use crate::{gmail::Mailer, tls::TlsFiles};

pub struct Settings {
    /// In lowercase.
    pub allowed_senders: Vec<String>,
    pub max_message_size: usize,
    pub max_connections: usize,
    pub idle_timeout: Duration,
    pub shutdown_timeout: Duration,
}

/// Serves until `shutdown`, then lets the messages being received or sent finish.
pub async fn serve(
    listener: TcpListener,
    settings: Arc<Settings>,
    tls: Option<Arc<TlsFiles>>,
    mailer: Arc<impl Mailer>,
    shutdown: CancellationToken,
) {
    let slots = Arc::new(Semaphore::new(settings.max_connections));
    let sessions = TaskTracker::new();
    loop {
        let accepted = async {
            let slot = slots.clone().acquire_owned().await;
            (slot, listener.accept().await)
        };
        let (slot, accepted) = tokio::select! {
            () = shutdown.cancelled() => break,
            accepted = accepted => accepted,
        };
        let (stream, peer) = match accepted {
            Ok(accepted) => accepted,
            Err(error) => {
                // Out of file descriptors, typically: accepting again at once would spin.
                warn!(%error, "cannot accept a connection");
                tokio::time::sleep(Duration::from_millis(100)).await;
                continue;
            }
        };
        let (settings, tls, mailer, shutdown) = (
            settings.clone(),
            tls.clone(),
            mailer.clone(),
            shutdown.clone(),
        );
        let session = async move {
            let _slot = slot;
            match session::run(stream, &settings, tls.as_deref(), &*mailer, &shutdown).await {
                Ok(()) => debug!("connection closed"),
                Err(error) => debug!(%error, "connection lost"),
            }
        };
        sessions.spawn(session.instrument(info_span!("connection", %peer)));
    }
    drop(listener);
    sessions.close();
    if timeout(settings.shutdown_timeout, sessions.wait())
        .await
        .is_err()
    {
        warn!(count = sessions.len(), "connections cut by the shutdown");
    }
}
