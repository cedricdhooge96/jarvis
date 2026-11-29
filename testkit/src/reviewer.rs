//! The fake command reviewer (`fake-reviewer`) for the engine's tests.

use std::path::PathBuf;
use std::sync::OnceLock;

/// The built `fake-reviewer` binary, built once per test process, as
/// [`crate::ssh::stub_ssh`] builds the stub `ssh`.
///
/// # Errors
/// The build failed or named no executable: the reason, cargo's output with it.
pub fn fake_reviewer() -> Result<PathBuf, String> {
    static BUILT: OnceLock<Result<PathBuf, String>> = OnceLock::new();
    BUILT
        .get_or_init(|| crate::claude::build_bin("fake-reviewer"))
        .clone()
}
