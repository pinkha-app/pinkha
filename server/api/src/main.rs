use std::sync::Arc;

use pinkha_api::application::ports::{AttestVerifier, Objects, Store};
use pinkha_api::application::publisher::{Publisher, Settings};
use pinkha_api::config::{self, AttestMode, Config};
use pinkha_api::infrastructure::app_attest::{AppleAppAttest, AttestOff};
use pinkha_api::infrastructure::dynamo::DynamoStore;
use pinkha_api::infrastructure::memory::{MemoryObjects, MemoryStore};
use pinkha_api::infrastructure::s3::S3Objects;
use pinkha_api::infrastructure::system::{OsRandom, SystemClock};
use pinkha_api::interface::routes::router;

#[tokio::main]
async fn main() -> Result<(), lambda_http::Error> {
    // Logs carry no IP, no token, no header: only what tracing is told.
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "pinkha_api=info".into()),
        )
        .without_time()
        .init();

    let cfg = Config::from_env().map_err(|error| error.0)?;

    let attest: Arc<dyn AttestVerifier> = match cfg.attest {
        AttestMode::Apple(environment) => {
            Arc::new(AppleAppAttest::pinkha(environment).map_err(|error| error.0)?)
        }
        AttestMode::Off => {
            tracing::warn!("ATTEST_MODE=off: every request is trusted (local only)");
            Arc::new(AttestOff::new())
        }
    };

    let (store, objects): (Arc<dyn Store>, Arc<dyn Objects>) = match (&cfg.table, &cfg.bucket) {
        (Some(table), Some(bucket)) => {
            let aws = aws_config::load_from_env().await;
            (
                Arc::new(DynamoStore::new(aws_sdk_dynamodb::Client::new(&aws), table)),
                Arc::new(S3Objects::new(aws_sdk_s3::Client::new(&aws), bucket)),
            )
        }
        _ => {
            tracing::warn!("no PAGES_TABLE/PAGES_BUCKET: in-memory store, fake upload URLs");
            (
                Arc::new(MemoryStore::default()),
                Arc::new(MemoryObjects::default()),
            )
        }
    };

    let publisher = Arc::new(Publisher {
        store,
        objects,
        attest,
        clock: Arc::new(SystemClock),
        random: Arc::new(OsRandom::new()),
        settings: Settings::new(cfg.pages_host.clone()),
    });
    let app = router(publisher);

    if config::is_lambda() {
        lambda_http::run(app).await
    } else {
        let address = format!("127.0.0.1:{}", cfg.port);
        tracing::info!("listening on http://{address}");
        let listener = tokio::net::TcpListener::bind(&address).await?;
        axum::serve(listener, app).await?;
        Ok(())
    }
}
