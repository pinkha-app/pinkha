//! HTTP surface of PUBLISH-API.md § 5. Handlers only translate: headers and
//! body in, use case, JSON out.

use std::sync::Arc;

use axum::body::Bytes;
use axum::extract::{DefaultBodyLimit, Path, State};
use axum::http::{HeaderMap, Method, StatusCode, Uri};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post, put};
use axum::{Json, Router};
use publish_api::{
    ASSERTION_HEADER, ATTEST_KEY_HEADER, ErrorCode, HealthResponse, RegisterKeyRequest,
};

use crate::application::error::ApiError;
use crate::application::publisher::{Publisher, Signature};

/// A manifest of 100 images is ~15 KB; anything far above is not a manifest.
const MAX_BODY_BYTES: usize = 64 * 1024;

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        let status =
            StatusCode::from_u16(self.code.status()).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR);
        (status, Json(self.body())).into_response()
    }
}

pub fn router(publisher: Arc<Publisher>) -> Router {
    Router::new()
        .route("/health", get(health))
        .route("/attest/challenge", post(challenge))
        .route("/attest/keys", post(register_key))
        .route("/pages", post(create_page))
        .route("/pages/{id}", put(put_page).delete(delete_page))
        .layer(DefaultBodyLimit::max(MAX_BODY_BYTES))
        .with_state(publisher)
}

fn header<'h>(headers: &'h HeaderMap, name: &str) -> Option<&'h str> {
    headers.get(name).and_then(|value| value.to_str().ok())
}

fn signature(headers: &HeaderMap) -> Signature<'_> {
    Signature {
        key_id: header(headers, ATTEST_KEY_HEADER),
        assertion: header(headers, ASSERTION_HEADER),
    }
}

fn bearer(headers: &HeaderMap) -> Option<&str> {
    header(headers, "authorization")?.strip_prefix("Bearer ")
}

async fn health() -> Json<HealthResponse> {
    Json(HealthResponse {
        status: "ok".into(),
    })
}

async fn challenge(State(publisher): State<Arc<Publisher>>) -> Response {
    match publisher.issue_challenge().await {
        Ok(body) => Json(body).into_response(),
        Err(error) => error.into_response(),
    }
}

async fn register_key(State(publisher): State<Arc<Publisher>>, body: Bytes) -> Response {
    let request: RegisterKeyRequest = match serde_json::from_slice(&body) {
        Ok(request) => request,
        Err(error) => {
            return ApiError::new(ErrorCode::PayloadInvalid, format!("Body: {error}"))
                .into_response();
        }
    };
    match publisher.register_key(&request).await {
        Ok(()) => StatusCode::NO_CONTENT.into_response(),
        Err(error) => error.into_response(),
    }
}

async fn create_page(
    State(publisher): State<Arc<Publisher>>,
    method: Method,
    uri: Uri,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    let result = async {
        let key = publisher
            .authenticate(method.as_str(), uri.path(), &body, signature(&headers))
            .await?;
        publisher.create_page(&key).await
    }
    .await;
    match result {
        Ok(body) => (StatusCode::CREATED, Json(body)).into_response(),
        Err(error) => error.into_response(),
    }
}

async fn put_page(
    State(publisher): State<Arc<Publisher>>,
    Path(page_id): Path<String>,
    method: Method,
    uri: Uri,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    let result = async {
        let key = publisher
            .authenticate(method.as_str(), uri.path(), &body, signature(&headers))
            .await?;
        publisher
            .put_page(&key, &page_id, bearer(&headers), &body)
            .await
    }
    .await;
    match result {
        Ok(body) => Json(body).into_response(),
        Err(error) => error.into_response(),
    }
}

async fn delete_page(
    State(publisher): State<Arc<Publisher>>,
    Path(page_id): Path<String>,
    headers: HeaderMap,
) -> Response {
    match publisher.delete_page(&page_id, bearer(&headers)).await {
        Ok(()) => StatusCode::NO_CONTENT.into_response(),
        Err(error) => error.into_response(),
    }
}
