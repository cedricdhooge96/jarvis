//! `helper::login_env::read` leaves the process with the threads it had: what makes `main`'s
//! `set_var` after it sound. One test in its own binary, so no other test's thread counts.

#![cfg(target_os = "linux")]
#![expect(
    clippy::unwrap_used,
    reason = "clippy.toml allows unwrap inside #[test] fns only, not in the helpers they share"
)]

use std::fs;
use std::time::Duration;

use jarvis_engine::helper::login_env;
use testkit::proc::script;

fn threads() -> usize {
    fs::read_dir("/proc/self/task").unwrap().count()
}

#[test]
fn reading_the_login_env_starts_no_thread_and_leaves_none() {
    let dir = tempfile::tempdir().unwrap();
    let during = dir.path().join("during");
    let shell = dir.path().join("shell");
    // The shell counts its parent's threads while the read is running.
    script(
        &shell,
        &format!(
            "#!/bin/sh\nls /proc/$PPID/task | wc -l > '{}'\nexec /bin/sh -c \"$2\"\n",
            during.display()
        ),
    );
    let before = threads();
    let vars = login_env::read(shell.to_str().unwrap(), Duration::from_secs(5));
    assert!(vars.is_some());
    assert_eq!(threads(), before, "after the read");
    let during: usize = fs::read_to_string(during).unwrap().trim().parse().unwrap();
    assert_eq!(during, before, "during the read");
}
