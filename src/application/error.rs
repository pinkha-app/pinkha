use std::fmt;
use uuid::Uuid;

/// Application-level error type used across all layers of pinkha.
#[derive(Debug)]
pub enum PinkhaError {
    /// A resource with the given ID could not be found.
    NotFound(Uuid),
    /// The requested operation is semantically invalid (e.g. moving a block into itself).
    InvalidOperation(String),
    /// An underlying I/O error.
    Io(std::io::Error),
    /// A JSON serialisation or deserialisation error.
    Json(serde_json::Error),
    /// A storage error — message is converted to a string so that the application layer
    /// does not depend on a specific storage implementation (e.g. rusqlite).
    Db(String),
    /// A purge could not move an item to the system trash. Pinkha never
    /// deletes a user file itself, so the item stays where it was (in the
    /// vault's compost) and the user is told why.
    TrashUnavailable { path: String, detail: String },
    /// The item's file is known (an iCloud placeholder) but its bytes are
    /// not on this device yet. Nothing was read or written; the download
    /// has been asked for, and the same call works once it arrives.
    NotDownloaded { path: String },
    /// The leaf's file changed elsewhere (another app, another device)
    /// since it was loaded: saving the loaded version would silently undo
    /// that change, so nothing was written. Reload, or keep both.
    Conflict { leaf_id: Uuid },
}

impl fmt::Display for PinkhaError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            PinkhaError::NotFound(id) => write!(f, "resource not found: {id}"),
            PinkhaError::InvalidOperation(msg) => write!(f, "invalid operation: {msg}"),
            PinkhaError::Io(e) => write!(f, "I/O error: {e}"),
            PinkhaError::Json(e) => write!(f, "JSON error: {e}"),
            PinkhaError::Db(msg) => write!(f, "book error: {msg}"),
            PinkhaError::TrashUnavailable { path, detail } => write!(
                f,
                "`{path}` could not be moved to the trash and stays in the compost: {detail}"
            ),
            PinkhaError::NotDownloaded { path } => {
                write!(f, "`{path}` is not downloaded on this device yet")
            }
            PinkhaError::Conflict { leaf_id } => {
                write!(f, "leaf {leaf_id} changed elsewhere since it was loaded")
            }
        }
    }
}

impl std::error::Error for PinkhaError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            PinkhaError::Io(e) => Some(e),
            PinkhaError::Json(e) => Some(e),
            PinkhaError::NotFound(_) => None,
            PinkhaError::InvalidOperation(_) => None,
            PinkhaError::Db(_) => None,
            PinkhaError::TrashUnavailable { .. } => None,
            PinkhaError::NotDownloaded { .. } => None,
            PinkhaError::Conflict { .. } => None,
        }
    }
}

impl From<std::io::Error> for PinkhaError {
    fn from(e: std::io::Error) -> Self {
        Self::Io(e)
    }
}

impl From<serde_json::Error> for PinkhaError {
    fn from(e: serde_json::Error) -> Self {
        Self::Json(e)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::error::Error;
    use std::io;

    #[test]
    fn a_trash_failure_names_the_item_and_says_it_stayed() {
        let err = PinkhaError::TrashUnavailable {
            path: ".trash/Note.md".into(),
            detail: "unsupported".into(),
        };
        let msg = err.to_string();
        assert!(msg.contains(".trash/Note.md") && msg.contains("stays in the compost"));
        assert!(err.source().is_none());
        assert!(!crate::application::resilience::is_transient(&err));
    }

    #[test]
    fn a_placeholder_names_its_file_and_is_not_retried_by_the_backoff() {
        let err = PinkhaError::NotDownloaded {
            path: "Notes/Pain.md".into(),
        };
        assert!(err.to_string().contains("Notes/Pain.md"));
        assert!(err.to_string().contains("not downloaded"));
        assert!(err.source().is_none());
        // Retrying in a loop would only ask for the same download again.
        assert!(!crate::application::resilience::is_transient(&err));
    }

    #[test]
    fn a_conflict_names_its_leaf_and_is_never_retried() {
        let id = Uuid::new_v4();
        let err = PinkhaError::Conflict { leaf_id: id };
        assert!(err.to_string().contains(&id.to_string()));
        assert!(err.to_string().contains("changed elsewhere"));
        assert!(err.source().is_none());
        // Retrying would write the stale version: never automatic.
        assert!(!crate::application::resilience::is_transient(&err));
    }

    #[test]
    fn test_display_non_trouve() {
        let id = Uuid::new_v4();
        let msg = PinkhaError::NotFound(id).to_string();
        assert!(msg.contains("not found"));
        assert!(msg.contains(&id.to_string()));
    }

    #[test]
    fn test_display_io() {
        let err = PinkhaError::Io(io::Error::new(io::ErrorKind::PermissionDenied, "refusé"));
        assert!(err.to_string().contains("I/O"));
    }

    #[test]
    fn test_display_json() {
        let json_err = serde_json::from_str::<serde_json::Value>("invalide").unwrap_err();
        let err = PinkhaError::Json(json_err);
        assert!(err.to_string().contains("JSON"));
    }

    #[test]
    fn test_from_io() {
        let err: PinkhaError = io::Error::other("test").into();
        assert!(matches!(err, PinkhaError::Io(_)));
    }

    #[test]
    fn test_from_json() {
        let json_err = serde_json::from_str::<serde_json::Value>("invalide").unwrap_err();
        let err: PinkhaError = json_err.into();
        assert!(matches!(err, PinkhaError::Json(_)));
    }

    #[test]
    fn test_source_io_est_some() {
        let err = PinkhaError::Io(io::Error::other("test"));
        assert!(err.source().is_some());
    }

    #[test]
    fn test_source_non_trouve_est_none() {
        let err = PinkhaError::NotFound(Uuid::new_v4());
        assert!(err.source().is_none());
    }

    #[test]
    fn test_display_operation_invalide() {
        let err = PinkhaError::InvalidOperation("bloc non textuel".to_string());
        assert!(err.to_string().contains("invalid"));
        assert!(err.to_string().contains("bloc non textuel"));
    }

    #[test]
    fn test_source_operation_invalide_est_none() {
        let err = PinkhaError::InvalidOperation("x".to_string());
        assert!(err.source().is_none());
    }
}
