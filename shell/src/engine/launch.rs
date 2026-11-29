//! How to start the engine child.

use std::path::{Path, PathBuf};
use std::time::Duration;

/// Everything the supervisor needs to start one engine child.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LaunchSpec {
    /// The program to run.
    pub program: PathBuf,
    /// Its arguments.
    pub args: Vec<String>,
    /// Environment variables added to the shell's own.
    pub env: Vec<(String, String)>,
    /// The working directory; the shell's own when `None`.
    pub cwd: Option<PathBuf>,
    /// How long `hello`'s reply may take; after that the status becomes `Stopped`.
    pub hello_timeout: Duration,
}

/// The one engine the shell runs, natively: `serve --data-dir <data_dir> --helpers-dir
/// <helpers_dir> --web-root <web_root>`, the folder of helper builds and the built HUD the bundle
/// carries (the gateway serves the latter only once the user turns it on). A debug build adds
/// `--dev` and the whitespace-split `JARVIS_ENGINE_ARGS`.
#[must_use]
pub fn native_launch(
    engine: &Path,
    data_dir: &Path,
    helpers_dir: &Path,
    web_root: &Path,
) -> LaunchSpec {
    let extra = std::env::var(EXTRA_ARGS).ok();
    native_launch_with(engine, data_dir, helpers_dir, web_root, extra.as_deref())
}

/// Extra engine arguments for a debug build, split on whitespace (`--seed <fixture>`).
const EXTRA_ARGS: &str = "JARVIS_ENGINE_ARGS";

/// How long the native engine may take to answer `hello`.
const NATIVE_HELLO_TIMEOUT: Duration = Duration::from_secs(10);

/// [`native_launch`] with the value of `JARVIS_ENGINE_ARGS` passed in, so a test needs no
/// process-wide environment change.
fn native_launch_with(
    engine: &Path,
    data_dir: &Path,
    helpers_dir: &Path,
    web_root: &Path,
    extra: Option<&str>,
) -> LaunchSpec {
    let mut args = vec![
        "serve".to_owned(),
        "--data-dir".to_owned(),
        data_dir.to_string_lossy().into_owned(),
        "--helpers-dir".to_owned(),
        helpers_dir.to_string_lossy().into_owned(),
        "--web-root".to_owned(),
        web_root.to_string_lossy().into_owned(),
    ];
    // A release build never passes `--dev` (design section 4, Dev frame).
    if cfg!(debug_assertions) {
        args.push("--dev".to_owned());
        args.extend(
            extra
                .unwrap_or_default()
                .split_whitespace()
                .map(str::to_owned),
        );
    }
    LaunchSpec {
        program: engine.to_path_buf(),
        args,
        env: Vec::new(),
        cwd: None,
        hello_timeout: NATIVE_HELLO_TIMEOUT,
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;
    use std::time::Duration;

    use super::native_launch_with;

    #[test]
    fn native_launch_adds_dev_and_extra_args_in_debug() {
        let spec = native_launch_with(
            Path::new("/opt/jarvis-engine"),
            Path::new("/data"),
            Path::new("/res/helpers"),
            Path::new("/res/web"),
            Some(" --seed  fixtures/working.json "),
        );
        let mut expected = vec![
            "serve",
            "--data-dir",
            "/data",
            "--helpers-dir",
            "/res/helpers",
            "--web-root",
            "/res/web",
        ];
        if cfg!(debug_assertions) {
            expected.extend(["--dev", "--seed", "fixtures/working.json"]);
        }
        assert_eq!(spec.program, Path::new("/opt/jarvis-engine"));
        assert_eq!(spec.args, expected);
        assert_eq!(spec.hello_timeout, Duration::from_secs(10));
        assert_eq!(spec.env, Vec::<(String, String)>::new());
        assert_eq!(spec.cwd, None);
    }

    /// The helpers and the web root come right after the data folder, before any debug flag, in
    /// a release build too.
    #[test]
    fn the_helpers_dir_and_the_web_root_follow_the_data_dir() {
        let spec = native_launch_with(
            Path::new("/opt/jarvis-engine"),
            Path::new("/data"),
            Path::new("/res/helpers"),
            Path::new("/res/web"),
            None,
        );
        assert_eq!(
            spec.args.get(..7),
            Some(
                &[
                    "serve",
                    "--data-dir",
                    "/data",
                    "--helpers-dir",
                    "/res/helpers",
                    "--web-root",
                    "/res/web"
                ]
                .map(str::to_owned)[..]
            )
        );
    }
}
