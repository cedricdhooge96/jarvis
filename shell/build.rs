use std::path::Path;
use std::process::Command;

#[path = "src/update/slug.rs"]
mod slug;

/// The repository the app updates from (`update.rs`'s `UPDATE_REPO`): the build's own
/// `JARVIS_UPDATE_REPO` when it is set (D18: `release.yml` passes the repository variable, so the
/// last private release can name the public repository), else `GITHUB_REPOSITORY` when CI builds,
/// else the `origin` remote of this checkout, so no slug is written in a committed file.
fn update_repo() -> Result<String, String> {
    println!("cargo:rerun-if-env-changed=JARVIS_UPDATE_REPO");
    println!("cargo:rerun-if-env-changed=GITHUB_REPOSITORY");
    let from_env = std::env::var("GITHUB_REPOSITORY").ok();
    let told = std::env::var("JARVIS_UPDATE_REPO").ok();
    if let Some(repo) = slug::chosen_repo(told.as_deref(), from_env.as_deref())? {
        return Ok(repo);
    }
    let remote = Command::new("git")
        .args(["remote", "get-url", "origin"])
        .current_dir(env!("CARGO_MANIFEST_DIR"))
        .output()
        .ok()
        .filter(|output| output.status.success())
        .map(|output| String::from_utf8_lossy(&output.stdout).into_owned());
    remote
        .as_deref()
        .and_then(slug::slug_of_remote)
        // The remote's text stays out of the message: a remote URL can hold a credential.
        .ok_or_else(|| {
            format!(
                "no repository to update from: JARVIS_UPDATE_REPO is unset, GITHUB_REPOSITORY is \
                 {from_env:?} and `git remote get-url origin` names no GitHub owner/name"
            )
        })
}

fn main() {
    match update_repo() {
        Ok(repo) => println!("cargo:rustc-env=JARVIS_UPDATE_REPO={repo}"),
        Err(error) => {
            println!("cargo:warning={error}");
            std::process::exit(1);
        }
    }
    // tauri-build embeds its Windows app manifest (Common Controls v6, which tauri's default
    // `common-controls-v6` feature imports from) through a resource linked into the bins only, so
    // a test binary of this crate dies at load with STATUS_ENTRYPOINT_NOT_FOUND. The same manifest
    // goes in through the linker instead, which reaches every binary the package links.
    let windows = tauri_build::WindowsAttributes::new_without_app_manifest();
    if let Err(error) =
        tauri_build::try_build(tauri_build::Attributes::new().windows_attributes(windows))
    {
        println!("cargo:warning={error:#}");
        std::process::exit(1);
    }
    if std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc") {
        let manifest = Path::new(env!("CARGO_MANIFEST_DIR")).join("windows-app-manifest.xml");
        println!("cargo:rerun-if-changed=windows-app-manifest.xml");
        println!("cargo:rustc-link-arg=/MANIFEST:EMBED");
        println!("cargo:rustc-link-arg=/MANIFESTINPUT:{}", manifest.display());
    }
}
