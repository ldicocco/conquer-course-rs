//! `cc-server`: leaderboards whose every row was replayed by the referee.
//!
//! ```sh
//! cargo run -p cc-server --release -- serve --db /tmp/cc.sqlite          # :3000
//! cargo run -p cc-server --release -- serve --web web/dist             # and the game
//! cargo run -p cc-server -- sweep --db /tmp/cc.sqlite    # apply the expiry rules now
//! cargo run -p cc-server -- audit --db /tmp/cc.sqlite    # replay everything stored
//! ```

use std::error::Error;
use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::Arc;
use std::time::Duration;

use cc_server::Service;
use cc_server::http::{Options, Rate, router};
use cc_server::policy::Policy;
use clap::{Parser, Subcommand};

#[derive(Parser)]
#[command(about = "The ConquerCourse server: replays every ranked run")]
struct Args {
    #[command(subcommand)]
    command: Command,
}

// ANCHOR: commands
#[derive(Subcommand)]
enum Command {
    /// Serve the API (and, with --web, the browser build).
    Serve {
        /// The SQLite file; created if missing.
        #[arg(long, default_value = "conquer-course.sqlite")]
        db: PathBuf,
        /// The address and port to listen on.
        #[arg(long, default_value = "127.0.0.1:3000")]
        addr: SocketAddr,
        /// Serve this directory (web/dist) at `/`.
        #[arg(long)]
        web: Option<PathBuf>,
        /// No per-address rate limit (local testing).
        #[arg(long)]
        no_rate_limit: bool,
    },
    /// Apply the expiry rules now (`serve` also does, every hour).
    Sweep {
        #[arg(long, default_value = "conquer-course.sqlite")]
        db: PathBuf,
    },
    /// Replay every stored run and course proof with this build's referee.
    Audit {
        #[arg(long, default_value = "conquer-course.sqlite")]
        db: PathBuf,
    },
}
// ANCHOR_END: commands

fn main() -> ExitCode {
    let result = match Args::parse().command {
        Command::Serve {
            db,
            addr,
            web,
            no_rate_limit,
        } => serve(db, addr, web, no_rate_limit),
        Command::Sweep { db } => sweep(&db),
        Command::Audit { db } => audit(&db),
    };
    match result {
        Ok(code) => code,
        Err(e) => {
            eprintln!("error: {e}");
            ExitCode::FAILURE
        }
    }
}

/// What fails a command: its message is printed after `error:`.
type Result<T> = std::result::Result<T, Box<dyn Error>>;

fn open(db: &Path) -> Result<Service> {
    Service::open(db, Policy::default())
        .map_err(|e| format!("{}: {e}", db.display()).into())
}

// ANCHOR: serve
#[tokio::main]
async fn serve(
    db: PathBuf,
    addr: SocketAddr,
    web: Option<PathBuf>,
    no_rate_limit: bool,
) -> Result<ExitCode> {
    let service = Arc::new(open(&db)?);
    // The expiry rules, now and every hour after.
    let sweeper = Arc::clone(&service);
    tokio::spawn(async move {
        let mut every = tokio::time::interval(Duration::from_secs(3600));
        loop {
            every.tick().await;
            let service = Arc::clone(&sweeper);
            match tokio::task::spawn_blocking(move || service.sweep()).await {
                Ok(Ok(swept)) => eprintln!("sweep: {swept:?}"),
                Ok(Err(e)) => eprintln!("sweep failed: {e}"),
                Err(e) => eprintln!("sweep failed: {e}"),
            }
        }
    });
    let options = Options {
        web,
        rate: (!no_rate_limit).then_some(Rate::DEFAULT),
    };
    let app = router(service, &options);
    let listener = tokio::net::TcpListener::bind(addr)
        .await
        .map_err(|e| format!("{addr}: {e}"))?;
    eprintln!("cc-server on http://{addr}/ (database {})", db.display());
    // The rate limiter and new players are counted by the peer's address.
    axum::serve(
        listener,
        app.into_make_service_with_connect_info::<SocketAddr>(),
    )
    .with_graceful_shutdown(async {
        let _ = tokio::signal::ctrl_c().await;
    })
    .await?;
    Ok(ExitCode::SUCCESS)
}
// ANCHOR_END: serve

fn sweep(db: &Path) -> Result<ExitCode> {
    let swept = open(db)?.sweep()?;
    println!(
        "removed {} courses, {} runs, {} players, {} counters",
        swept.courses, swept.runs, swept.players, swept.counters
    );
    Ok(ExitCode::SUCCESS)
}

// ANCHOR: audit_command
fn audit(db: &Path) -> Result<ExitCode> {
    let audit = open(db)?.audit()?;
    for failure in &audit.failures {
        println!("{failure}");
    }
    println!(
        "audited {} runs and {} courses: {} failed",
        audit.runs,
        audit.courses,
        audit.failures.len()
    );
    Ok(if audit.failures.is_empty() {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    })
}
// ANCHOR_END: audit_command
