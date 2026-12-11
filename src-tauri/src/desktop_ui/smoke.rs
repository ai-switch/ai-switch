//! Debug-only, opt-in smoke harness for isolated desktop UI recovery validation.
//! Compiled only on Windows debug desktop builds. Never resolves, reads or
//! writes installed-app paths, and never kills a process by name.
//!
//! `from_env()` is fail-closed: it returns `Some` only when
//! `AI_SWITCH_UI_RECOVERY_TEST_DIR` points to an absolute path under the repo's
//! `.codex-run/desktop-ui-recovery/<UUID>/` directory that already contains a
//! sentinel file. Anything else is rejected.

use std::path::{Path, PathBuf};

const SESSION_ENV: &str = "AI_SWITCH_UI_RECOVERY_TEST_DIR";
const SENTINEL_NAME: &str = ".recovery-smoke-sentinel";
const SESSION_DIR: &str = "desktop-ui-recovery";

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum SmokeError {
    NotAbsolute,
    NotFound,
    NotAllowed,
    MissingSentinel,
}

#[derive(Debug)]
pub(crate) struct SmokeSession {
    pub(crate) dir: PathBuf,
}

/// Pure path validation. Kept separate from `from_env` so tests exercise the
/// security boundary without mutating global environment state.
fn validate_session_dir(value: &str, repo_root: &Path) -> Result<PathBuf, SmokeError> {
    let candidate = PathBuf::from(value);
    if !candidate.is_absolute() {
        return Err(SmokeError::NotAbsolute);
    }
    let canonical = candidate.canonicalize().map_err(|_| SmokeError::NotFound)?;
    let allowed = repo_root
        .join(".codex-run")
        .join(SESSION_DIR)
        .canonicalize()
        .map_err(|_| SmokeError::NotAllowed)?;
    if !canonical.starts_with(&allowed) {
        return Err(SmokeError::NotAllowed);
    }
    let relative = canonical.strip_prefix(&allowed).map_err(|_| SmokeError::NotAllowed)?;
    let mut components = relative.components();
    let leaf = components.next().ok_or(SmokeError::NotAllowed)?;
    // Exactly one directory level, and its name must be a UUID.
    if components.next().is_some() {
        return Err(SmokeError::NotAllowed);
    }
    let name = leaf.as_os_str().to_str().ok_or(SmokeError::NotAllowed)?;
    if uuid::Uuid::parse_str(name).is_err() {
        return Err(SmokeError::NotAllowed);
    }
    if !canonical.join(SENTINEL_NAME).is_file() {
        return Err(SmokeError::MissingSentinel);
    }
    Ok(canonical)
}

impl SmokeSession {
    pub(crate) fn from_env() -> Result<Option<Self>, SmokeError> {
        let Ok(value) = std::env::var(SESSION_ENV) else {
            return Ok(None);
        };
        let repo_root = Path::new(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .ok_or(SmokeError::NotAllowed)?;
        let dir = validate_session_dir(&value, repo_root)?;
        Ok(Some(Self { dir }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_repo() -> PathBuf {
        let base = std::env::temp_dir().join(format!(
            "ai-switch-smoke-test-{}",
            uuid::Uuid::new_v4().as_simple()
        ));
        std::fs::create_dir_all(base.join(".codex-run").join(SESSION_DIR)).unwrap();
        base
    }

    fn valid_session(repo: &Path) -> PathBuf {
        let dir = repo
            .join(".codex-run")
            .join(SESSION_DIR)
            .join(uuid::Uuid::new_v4().as_simple().to_string());
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join(SENTINEL_NAME), "isolated-smoke-session").unwrap();
        dir
    }

    #[test]
    fn disabled_when_env_unset() {
        // No test in this suite sets the env var, so this is deterministic.
        if std::env::var(SESSION_ENV).is_ok() {
            return;
        }
        assert!(matches!(SmokeSession::from_env(), Ok(None)));
    }

    #[test]
    fn rejects_relative_path() {
        let repo = temp_repo();
        assert_eq!(
            validate_session_dir(".codex-run/desktop-ui-recovery/some-id", &repo),
            Err(SmokeError::NotAbsolute)
        );
    }

    #[test]
    fn rejects_path_outside_session_root() {
        let repo = temp_repo();
        let elsewhere = std::env::temp_dir().join(uuid::Uuid::new_v4().as_simple().to_string());
        std::fs::create_dir_all(&elsewhere).unwrap();
        assert_eq!(
            validate_session_dir(elsewhere.to_str().unwrap(), &repo),
            Err(SmokeError::NotAllowed)
        );
    }

    #[test]
    fn rejects_non_uuid_directory() {
        let repo = temp_repo();
        let dir = repo.join(".codex-run").join(SESSION_DIR).join("not-a-uuid");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join(SENTINEL_NAME), "x").unwrap();
        assert_eq!(
            validate_session_dir(dir.to_str().unwrap(), &repo),
            Err(SmokeError::NotAllowed)
        );
    }

    #[test]
    fn rejects_nested_path_below_a_session() {
        let repo = temp_repo();
        let session = valid_session(&repo);
        let nested = session.join("nested");
        std::fs::create_dir_all(&nested).unwrap();
        assert_eq!(
            validate_session_dir(nested.to_str().unwrap(), &repo),
            Err(SmokeError::NotAllowed)
        );
    }

    #[test]
    fn rejects_missing_sentinel() {
        let repo = temp_repo();
        let dir = repo
            .join(".codex-run")
            .join(SESSION_DIR)
            .join(uuid::Uuid::new_v4().as_simple().to_string());
        std::fs::create_dir_all(&dir).unwrap();
        assert_eq!(
            validate_session_dir(dir.to_str().unwrap(), &repo),
            Err(SmokeError::MissingSentinel)
        );
    }

    #[test]
    fn accepts_a_valid_isolated_session() {
        let repo = temp_repo();
        let dir = valid_session(&repo);
        assert_eq!(
            validate_session_dir(dir.to_str().unwrap(), &repo).unwrap(),
            dir.canonicalize().unwrap()
        );
    }
}
