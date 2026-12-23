use publish_api::{ErrorBody, ErrorCode, ManifestError};

use super::ports::StoreError;

/// An answer of the API that is not a success: the code the contract names,
/// and an English message for the client's logs. Never a token, never a path
/// to user content.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ApiError {
    pub code: ErrorCode,
    pub message: String,
}

impl ApiError {
    pub fn new(code: ErrorCode, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
        }
    }

    pub fn body(&self) -> ErrorBody {
        ErrorBody {
            error: self.code,
            message: self.message.clone(),
        }
    }
}

impl From<StoreError> for ApiError {
    fn from(error: StoreError) -> Self {
        tracing::error!(detail = %error.0, "storage failure");
        Self::new(ErrorCode::Internal, "Storage is unavailable, retry later.")
    }
}

impl From<ManifestError> for ApiError {
    fn from(error: ManifestError) -> Self {
        Self::new(error.code(), error.to_string())
    }
}
