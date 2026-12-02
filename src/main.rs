mod components;
mod probe;
mod report;
mod store;

use std::{env, path::PathBuf, time::Duration};

use anyhow::{Context, Result, ensure};
use futures_util::{StreamExt, stream};
use tokio::time::{self, MissedTickBehavior};
use topcoat::router::Router;

struct Config {
    targets: Vec<String>,
    interval: Duration,
    database: PathBuf,
}

impl Config {
    fn from_env() -> Result<Self> {
        let raw_targets = env::var("MONITOR_TARGETS")
            .context("set MONITOR_TARGETS to a comma-separated list of hosts or IP addresses")?;
        let mut targets = Vec::new();
        for target in raw_targets
            .split(',')
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            if !targets.iter().any(|existing| existing == target) {
                targets.push(target.to_owned());
            }
        }
        ensure!(
            !targets.is_empty(),
            "MONITOR_TARGETS must contain at least one target"
        );

        let seconds = match env::var("MONITOR_INTERVAL_SECONDS") {
            Ok(value) => value
                .parse::<u32>()
                .context("MONITOR_INTERVAL_SECONDS must be a positive integer")?,
            Err(env::VarError::NotPresent) => 30,
            Err(error) => return Err(error.into()),
        };
        ensure!(seconds > 0, "MONITOR_INTERVAL_SECONDS must be at least one");
        let database =
            env::var_os("DATABASE_PATH").map_or_else(|| "status.sqlite3".into(), PathBuf::from);
        Ok(Self {
            targets,
            interval: Duration::from_secs(seconds.into()),
            database,
        })
    }
}

async fn monitor(db: toasty::Db, config: Config) {
    let mut timer = time::interval(config.interval);
    timer.set_missed_tick_behavior(MissedTickBehavior::Skip);
    loop {
        timer.tick().await;
        let mut checks = stream::iter(config.targets.iter().cloned())
            .map(|target| async move {
                let result = probe::ping(&target).await;
                (target, result)
            })
            .buffer_unordered(8);
        while let Some((target, result)) = checks.next().await {
            if let Err(error) = store::record(&db, &target, result).await {
                tracing::error!(target, %error, "could not save check");
            }
        }
    }
}

fn main() -> Result<()> {
    // Load the environment before starting the multi-threaded runtime.
    match dotenvy::from_path(".env") {
        Ok(()) => {}
        Err(error) if error.not_found() => {}
        Err(error) => return Err(error).context("could not load .env"),
    }
    tracing_subscriber::fmt::init();
    run(Config::from_env()?)
}

#[tokio::main]
async fn run(config: Config) -> Result<()> {
    let db = store::open(&config.database)
        .await
        .with_context(|| format!("could not initialize {}", config.database.display()))?;
    let router = Router::builder()
        .with(report::State {
            db: db.clone(),
            targets: config.targets.clone(),
            interval_ms: config.interval.as_millis() as i64,
        })
        .page(report::index)
        .route(report::stylesheet)
        .build();
    tracing::info!(targets = ?config.targets, interval = ?config.interval, "starting monitor");
    let worker = tokio::spawn(monitor(db, config));
    let result = topcoat::start(router).await;
    worker.abort();
    let _ = worker.await;
    result.context("could not serve the report")
}
