//! Shift Daemon - Background Process Policy Service over systemd

use std::error::Error;
use std::sync::Arc;

use pyxis_shift::Shift;
use tokio::signal;
use tracing::{error, info, warn};

#[tokio::main]
async fn main() -> Result<(), Box<dyn Error>> {
    tracing_subscriber::fmt()
        .with_max_level(tracing::Level::INFO)
        .init();

    info!("Shift Process Manager Daemon v0.1.0 starting");

    let shift = Arc::new(Shift::new().await?);

    if let Err(e) = shift.register_echo().await {
        warn!("Initial Echo registration pending reconnect: {}", e);
    }

    start_supervision_loop(shift.clone());
    start_signal_handling(shift.clone());

    info!("Shift daemon ready");

    shutdown_signal().await;

    info!("Shift daemon shutting down");
    if let Err(e) = shift.shutdown_all().await {
        error!("Error during unit shutdown: {}", e);
    }

    Ok(())
}

fn start_supervision_loop(shift: Arc<Shift>) {
    tokio::spawn(async move {
        loop {
            tokio::time::sleep(tokio::time::Duration::from_secs(5)).await;

            if let Err(e) = shift.reconcile_units().await {
                error!("Unit reconciliation failed: {}", e);
            }
            if let Err(e) = shift.update_resource_usage().await {
                error!("Resource sampling failed: {}", e);
            }
        }
    });
}

fn start_signal_handling(shift: Arc<Shift>) {
    tokio::spawn(async move {
        if let Err(e) = shift.handle_signals().await {
            error!("Signal handler error: {}", e);
        }
    });
}

async fn shutdown_signal() {
    let ctrl_c = async {
        signal::ctrl_c()
            .await
            .expect("Failed to install CTRL+C signal handler");
    };

    #[cfg(unix)]
    let terminate = async {
        signal::unix::signal(signal::unix::SignalKind::terminate())
            .expect("Failed to install SIGTERM signal handler")
            .recv()
            .await;
    };

    #[cfg(not(unix))]
    let terminate = std::future::pending::<()>();

    tokio::select! {
        _ = ctrl_c => info!("Received CTRL+C signal"),
        _ = terminate => info!("Received SIGTERM signal"),
    }
}
