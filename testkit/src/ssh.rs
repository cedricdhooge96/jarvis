//! The stub `ssh` for the engine's tests.

use std::path::PathBuf;
use std::sync::OnceLock;

/// The built `stub-ssh` binary, built once per test process. Its own bin target is no
/// dependency of the engine's tests, so cargo builds it here, as [`crate::claude::fake_claude`]
/// builds the fake `claude`.
///
/// # Errors
/// The build failed or named no executable: the reason, cargo's output with it.
pub fn stub_ssh() -> Result<PathBuf, String> {
    static BUILT: OnceLock<Result<PathBuf, String>> = OnceLock::new();
    BUILT
        .get_or_init(|| crate::claude::build_bin("stub-ssh"))
        .clone()
}
