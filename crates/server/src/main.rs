use tablr_platform::db::Db;
use tablr_server::{
    config::Config,
    http::{self, AppState},
    seed::{self, Seeded},
    telemetry,
};
use tokio::net::TcpListener;

#[tokio::main]
async fn main() -> std::process::ExitCode {
    match run().await {
        Ok(()) => std::process::ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("tablr-server: {error}");
            std::process::ExitCode::FAILURE
        }
    }
}

async fn run() -> Result<(), Box<dyn std::error::Error>> {
    let config = Config::from_env()?;
    telemetry::init(config.log_format);

    let db = Db::connect(config.database_url.expose()).await?;
    db.migrate().await?;
    tracing::info!("database ready");

    match std::env::args().nth(1).as_deref() {
        None | Some("serve") => {}
        Some("seed") => {
            match seed::seed(&db).await? {
                Seeded::Created(id) => println!("created {} ({id})", seed::DEMO_NAME),
                Seeded::AlreadyThere(id) => println!("{} already exists ({id})", seed::DEMO_NAME),
            }
            return Ok(());
        }
        Some(other) => return Err(format!("unknown command {other:?}; use serve or seed").into()),
    }

    let listener = TcpListener::bind(config.listen_addr).await?;
    tracing::info!(addr = %config.listen_addr, "listening");

    axum::serve(listener, http::app(AppState { db }))
        .with_graceful_shutdown(shutdown_signal())
        .await?;

    tracing::info!("stopped");
    Ok(())
}

/// Resolves on Ctrl-C or SIGTERM, so in-flight requests finish before exit.
async fn shutdown_signal() {
    let ctrl_c = async {
        tokio::signal::ctrl_c().await.ok();
    };
    #[cfg(unix)]
    let terminate = async {
        if let Ok(mut s) = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())
        {
            s.recv().await;
        }
    };
    #[cfg(not(unix))]
    let terminate = std::future::pending::<()>();

    tokio::select! {
        () = ctrl_c => {}
        () = terminate => {}
    }
}
