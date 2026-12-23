use std::fmt;

use publish_api::{ErrorCode, ManifestError};

use super::ports::AttestFailure;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PublishError {
    /// This build has no API address.
    NotConfigured,
    /// No App Attest on this device (the simulator): nothing can be signed.
    AttestUnavailable,
    Attest(String),
    Keychain(String),
    /// No response from the server, after retries.
    Network(String),
    /// API Gateway kept throttling after retries.
    Throttled,
    /// The API answered with one of its documented errors.
    Rejected {
        code: ErrorCode,
        message: String,
    },
    /// Refused before asking: the page exceeds a documented limit.
    PageTooLarge(ManifestError),
    /// This leaf has no token on this device.
    NotPublished,
    Render(String),
    /// This image file still says where it was taken: the page is not
    /// published, since it would be public.
    ImageLocation(String),
    /// A response that breaks the contract.
    Protocol(String),
}

impl fmt::Display for PublishError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotConfigured => write!(f, "publishing is not configured in this build"),
            Self::AttestUnavailable => write!(f, "App Attest is not available on this device"),
            Self::Attest(detail) => write!(f, "App Attest: {detail}"),
            Self::Keychain(detail) => write!(f, "Keychain: {detail}"),
            Self::Network(detail) => write!(f, "network: {detail}"),
            Self::Throttled => write!(f, "the server is busy, try again in a few seconds"),
            Self::Rejected { code, message } => write!(f, "{code:?}: {message}"),
            Self::PageTooLarge(error) => write!(f, "{error}"),
            Self::NotPublished => write!(f, "this leaf is not published from this device"),
            Self::Render(detail) => write!(f, "render: {detail}"),
            Self::ImageLocation(file) => {
                write!(f, "{file} carries a location that could not be removed")
            }
            Self::Protocol(detail) => write!(f, "unexpected response: {detail}"),
        }
    }
}

impl std::error::Error for PublishError {}

impl From<AttestFailure> for PublishError {
    fn from(failure: AttestFailure) -> Self {
        match failure {
            AttestFailure::Unsupported => Self::AttestUnavailable,
            AttestFailure::InvalidKey(detail) | AttestFailure::Failed(detail) => {
                Self::Attest(detail)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_error_reads_as_a_sentence() {
        let cases = [
            PublishError::NotConfigured,
            PublishError::AttestUnavailable,
            PublishError::Attest("a".into()),
            PublishError::Keychain("k".into()),
            PublishError::Network("n".into()),
            PublishError::Throttled,
            PublishError::Rejected {
                code: ErrorCode::QuotaExceeded,
                message: "m".into(),
            },
            PublishError::PageTooLarge(ManifestError::TooManyAssets { count: 2, max: 1 }),
            PublishError::NotPublished,
            PublishError::Render("r".into()),
            PublishError::ImageLocation("i.jpg".into()),
            PublishError::Protocol("p".into()),
        ];
        for case in cases {
            assert!(!case.to_string().is_empty());
        }
    }

    #[test]
    fn attest_failures_keep_their_meaning() {
        assert_eq!(
            PublishError::from(AttestFailure::Unsupported),
            PublishError::AttestUnavailable
        );
        assert_eq!(
            PublishError::from(AttestFailure::Failed("x".into())),
            PublishError::Attest("x".into())
        );
        assert_eq!(
            PublishError::from(AttestFailure::InvalidKey("y".into())),
            PublishError::Attest("y".into())
        );
    }
}
