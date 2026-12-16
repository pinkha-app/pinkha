use serde::{Deserialize, Serialize};

/// Every error the API itself answers with, as `{"error": …, "message": …}`.
///
/// API Gateway's own throttling answers a 429 with `{"message":"Too Many
/// Requests"}` and no `error` field: a client must read a 429 that does not
/// parse as [`ErrorBody`] as "retry in a few seconds".
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ErrorCode {
    PayloadInvalid,
    AttestRequired,
    AttestInvalid,
    AttestCounter,
    AttestKeyUnknown,
    AttestationInvalid,
    ChallengeInvalid,
    TokenInvalid,
    PageNotFound,
    TooLarge,
    UnsupportedType,
    QuotaExceeded,
    StorageFull,
    Internal,
}

impl ErrorCode {
    pub fn status(self) -> u16 {
        match self {
            Self::PayloadInvalid | Self::AttestationInvalid => 400,
            Self::AttestRequired
            | Self::AttestInvalid
            | Self::AttestCounter
            | Self::AttestKeyUnknown
            | Self::ChallengeInvalid => 401,
            Self::TokenInvalid => 403,
            Self::PageNotFound => 404,
            Self::TooLarge => 413,
            Self::UnsupportedType => 415,
            Self::QuotaExceeded => 429,
            Self::StorageFull => 507,
            Self::Internal => 500,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ErrorBody {
    pub error: ErrorCode,
    /// English, for logs. The app shows its own localized text per code.
    pub message: String,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn codes_travel_in_snake_case() {
        let body = ErrorBody {
            error: ErrorCode::AttestKeyUnknown,
            message: "m".into(),
        };
        let json = serde_json::to_string(&body).expect("serializes");
        assert_eq!(json, r#"{"error":"attest_key_unknown","message":"m"}"#);
    }

    #[test]
    fn the_gateway_throttle_body_is_not_ours() {
        let gateway = r#"{"message":"Too Many Requests"}"#;
        assert!(serde_json::from_str::<ErrorBody>(gateway).is_err());
    }

    #[test]
    fn statuses_match_the_documented_table() {
        assert_eq!(ErrorCode::AttestCounter.status(), 401);
        assert_eq!(ErrorCode::TokenInvalid.status(), 403);
        assert_eq!(ErrorCode::StorageFull.status(), 507);
    }
}
