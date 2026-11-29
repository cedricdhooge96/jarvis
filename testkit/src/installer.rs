//! The fake installer (user-flow P5, Tasks 3 and 16): the downloads of the two official
//! installers, served on `127.0.0.1` from a site folder it builds, so an install from Jarvis
//! runs end to end with no network. The `fake-installer` binary serves it for `e2e-app`.
//!
//! # The layout under the base
//!
//! The helper's `install` frame carries a `base` (debug builds only, Task 1). Each official
//! address keeps its path and takes the base in place of its scheme and host:
//!
//! | Official address | On the fake |
//! | --- | --- |
//! | `https://claude.ai/install.sh` | `<base>/install.sh` |
//! | `https://api.github.com/repos/cli/cli/releases/latest` | `<base>/repos/cli/cli/releases/latest` |
//! | `https://github.com/cli/cli/releases/download/v<v>/<file>` | `<base>/cli/cli/releases/download/v<v>/<file>` |
//!
//! - `install.sh` behaves as C4 found the real one: run from a file with `sh` (or `bash`) and
//!   stdin `/dev/null`, with no terminal and no root, it makes `~/.local/bin` when missing,
//!   writes `~/.local/bin/claude` (a two-line script that runs the site's `claude` target, the
//!   fake `claude` in `e2e-app`) and prints `Installation complete`. It also appends `claude` to
//!   [`HOME_LOG`] in that home: the machine's own record that an installer ran there.
//! - `releases/latest` is the GitHub API's shape, cut to what a recipe reads: `tag_name`
//!   (`v<GH_VERSION>`), and `assets[]` with `name`, `size` and `browser_download_url` (on this
//!   fake, from the request's `Host`).
//! - The release holds `gh_<v>_linux_amd64.tar.gz` and `gh_<v>_linux_arm64.tar.gz`, each with
//!   `gh_<v>_linux_<arch>/bin/gh` (the site's `gh`, mode 755) as the real archives hold it, and
//!   `gh_<v>_checksums.txt`, one `<sha256>  <file>` line per file as the real one has (GNU and
//!   uutils `sha256sum -c` take a line of it, C9). No macOS archive yet (C4's Mac part is Task 20).
//!
//! A [`Fault`] changes one thing, for the recipe's fail-closed and no-hang tests (P5-R15,
//! Review Focus 3). Every request is one line `GET <path>` of `<root>/requests.log`
//! ([`FakeInstaller::requests`]). Only the files above are served: the answers are built at the
//! start and kept in memory, so no request path reaches the file system.

use std::collections::HashMap;
use std::fmt::Write as _;
use std::future::IntoFuture;
use std::io::Write as _;
use std::net::{SocketAddr, TcpListener};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{Arc, Mutex, PoisonError};
use std::thread::JoinHandle;

use axum::Router;
use axum::extract::{Request, State};
use axum::http::{StatusCode, header};
use axum::response::{IntoResponse, Response};
use sha2::{Digest, Sha256};
use tokio::sync::oneshot;

/// The GitHub CLI version the fake release carries (C4 found 2.106.0 the newest).
pub const GH_VERSION: &str = "2.106.0";

/// The file in a machine's home that the fake `claude` script appends `claude` to when it runs.
pub const HOME_LOG: &str = ".jarvis-fake-installer.log";

/// The site folder's log of the requests, one `GET <path>` a line.
pub const REQUESTS_LOG: &str = "requests.log";

/// The one thing a site gets wrong, or nothing.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Fault {
    /// The site as the real installers serve it.
    #[default]
    None,
    /// Each archive's checksum line holds another sum.
    BadSum,
    /// No checksums file: its address answers `404`.
    NoSums,
    /// The checksums file has no line for an archive.
    NoLine,
    /// The only line that holds an archive's name names another file (`<archive>.sbom.json`),
    /// with the archive's true sum: a match by substring passes it, an exact match does not.
    LookalikeLine,
    /// The `claude` script reads its stdin to the end first: it ends only with stdin closed.
    ReadsStdin,
}

impl Fault {
    /// The fault a `--fault` word names: `bad-sum`, `no-sums`, `no-line`, `lookalike-line`,
    /// `reads-stdin`; `none` is the default.
    #[must_use]
    pub fn from_word(word: &str) -> Option<Self> {
        Some(match word {
            "none" => Self::None,
            "bad-sum" => Self::BadSum,
            "no-sums" => Self::NoSums,
            "no-line" => Self::NoLine,
            "lookalike-line" => Self::LookalikeLine,
            "reads-stdin" => Self::ReadsStdin,
            _ => return None,
        })
    }
}

/// What a site is built from.
#[derive(Debug, Clone)]
pub struct SiteSpec {
    /// The folder the site is built in (made; its files are replaced).
    pub root: PathBuf,
    /// The program the installed `~/.local/bin/claude` runs.
    pub claude: PathBuf,
    /// The file the archives carry as `bin/gh`.
    pub gh: PathBuf,
    /// The one thing the site gets wrong.
    pub fault: Fault,
}

/// The release archive of the GitHub CLI for `os` (`linux`, `macOS`) and `arch` (`amd64`,
/// `arm64`), as the release names it: a `.tar.gz` on Linux, a `.zip` on macOS.
#[must_use]
pub fn gh_archive(os: &str, arch: &str) -> String {
    let ext = if os == "macOS" { "zip" } else { "tar.gz" };
    format!("gh_{GH_VERSION}_{os}_{arch}.{ext}")
}

/// The release's checksums file, `gh_<v>_checksums.txt`.
#[must_use]
pub fn gh_checksums() -> String {
    format!("gh_{GH_VERSION}_checksums.txt")
}

/// Why a site could not be built or served.
#[derive(Debug, thiserror::Error)]
pub enum SiteError {
    /// A file of the site could not be read or written.
    #[error("{what}: {source}")]
    Io {
        /// What was done.
        what: String,
        /// Why it failed.
        source: std::io::Error,
    },
    /// `tar` did not make an archive.
    #[error("tar could not pack {0}")]
    Tar(String),
}

fn io(what: impl Into<String>) -> impl FnOnce(std::io::Error) -> SiteError {
    let what = what.into();
    move |source| SiteError::Io { what, source }
}

/// One served file: its bytes and its type.
#[derive(Clone)]
struct Served {
    body: Vec<u8>,
    content_type: &'static str,
}

/// The built site: each served path and the request log.
struct Site {
    files: HashMap<String, Served>,
    log: Mutex<PathBuf>,
}

/// `value` as one single-quoted shell word.
fn quoted(value: &str) -> String {
    format!("'{}'", value.replace('\'', r"'\''"))
}

/// The fake Claude Code script.
fn claude_script(target: &Path, fault: Fault) -> String {
    let reads = if fault == Fault::ReadsStdin {
        "# The reads-stdin fault: stdin is read to its end first.\ncat >/dev/null\n"
    } else {
        ""
    };
    let target = quoted(&target.to_string_lossy());
    format!(
        "#!/bin/sh\n\
         # The fake installer's Claude Code script (testkit::installer).\n\
         set -eu\n\
         {reads}\
         bin=\"$HOME/.local/bin\"\n\
         mkdir -p \"$bin\"\n\
         cat > \"$bin/claude.part\" <<'JARVIS_FAKE_CLAUDE'\n\
         #!/bin/sh\n\
         exec {target} \"$@\"\n\
         JARVIS_FAKE_CLAUDE\n\
         chmod 755 \"$bin/claude.part\"\n\
         mv \"$bin/claude.part\" \"$bin/claude\"\n\
         printf 'claude\\n' >> \"$HOME/{HOME_LOG}\"\n\
         echo \"Claude Code successfully installed!\"\n\
         echo \"Installation complete\"\n"
    )
}

fn sha256_hex(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .fold(String::with_capacity(64), |mut hex, byte| {
            let _ = write!(hex, "{byte:02x}");
            hex
        })
}

/// Packs `gh` as `gh_<v>_linux_<arch>/bin/gh` into `root/<archive>` with the system's `tar`.
fn pack(root: &Path, gh: &[u8], arch: &str) -> Result<Vec<u8>, SiteError> {
    let archive = gh_archive("linux", arch);
    let top = archive.trim_end_matches(".tar.gz").to_owned();
    let staging = root.join("staging");
    let bin = staging.join(&top).join("bin");
    std::fs::create_dir_all(&bin).map_err(io(format!("make {}", bin.display())))?;
    let file = bin.join("gh");
    std::fs::write(&file, gh).map_err(io(format!("write {}", file.display())))?;
    // Only Unix has a mode bit to set; Windows marks no file executable.
    #[cfg(unix)]
    set_executable(&file)?;
    let out = root.join(&archive);
    let status = Command::new("tar")
        .arg("-czf")
        .arg(&out)
        .arg("-C")
        .arg(&staging)
        .arg(&top)
        .status()
        .map_err(io("run tar"))?;
    if !status.success() {
        return Err(SiteError::Tar(archive));
    }
    std::fs::read(&out).map_err(io(format!("read {}", out.display())))
}

#[cfg(unix)]
fn set_executable(path: &Path) -> Result<(), SiteError> {
    use std::os::unix::fs::PermissionsExt as _;
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755))
        .map_err(io(format!("chmod {}", path.display())))
}

/// The checksums file's text for `archives` (name, bytes) under `fault`.
fn checksums(archives: &[(String, Vec<u8>)], fault: Fault) -> String {
    let mut text = String::new();
    for (name, bytes) in archives {
        let sum = sha256_hex(bytes);
        match fault {
            Fault::NoLine => {}
            Fault::BadSum => {
                let _ = writeln!(text, "{}  {name}", sha256_hex(sum.as_bytes()));
            }
            Fault::LookalikeLine => {
                let _ = writeln!(text, "{sum}  {name}.sbom.json");
            }
            _ => {
                let _ = writeln!(text, "{sum}  {name}");
            }
        }
    }
    // A line for a file this fake does not serve, as the real file lists every platform's.
    let windows = format!("gh_{GH_VERSION}_windows_amd64.zip");
    let _ = writeln!(text, "{}  {windows}", sha256_hex(windows.as_bytes()));
    text
}

impl Site {
    fn build(spec: &SiteSpec) -> Result<Self, SiteError> {
        let root = &spec.root;
        std::fs::create_dir_all(root).map_err(io(format!("make {}", root.display())))?;
        let gh = std::fs::read(&spec.gh).map_err(io(format!("read {}", spec.gh.display())))?;
        let script = claude_script(&spec.claude, spec.fault);
        let mut files = HashMap::new();
        files.insert(
            "/install.sh".to_owned(),
            Served {
                body: script.into_bytes(),
                content_type: "text/plain; charset=utf-8",
            },
        );
        let release = format!("/cli/cli/releases/download/v{GH_VERSION}/");
        let mut archives = Vec::new();
        for arch in ["amd64", "arm64"] {
            let name = gh_archive("linux", arch);
            let bytes = pack(root, &gh, arch)?;
            files.insert(
                format!("{release}{name}"),
                Served {
                    body: bytes.clone(),
                    content_type: "application/gzip",
                },
            );
            archives.push((name, bytes));
        }
        if spec.fault != Fault::NoSums {
            let text = checksums(&archives, spec.fault);
            let path = root.join(gh_checksums());
            std::fs::write(&path, &text).map_err(io(format!("write {}", path.display())))?;
            files.insert(
                format!("{release}{}", gh_checksums()),
                Served {
                    body: text.into_bytes(),
                    content_type: "text/plain; charset=utf-8",
                },
            );
        }
        let log = root.join(REQUESTS_LOG);
        std::fs::write(&log, "").map_err(io(format!("write {}", log.display())))?;
        Ok(Self {
            files,
            log: Mutex::new(log),
        })
    }

    /// The `releases/latest` answer, its download addresses on `base`.
    fn latest(&self, base: &str) -> Vec<u8> {
        let release = format!("/cli/cli/releases/download/v{GH_VERSION}/");
        let mut assets: Vec<_> = self
            .files
            .iter()
            .filter_map(|(path, served)| {
                let name = path.strip_prefix(&release)?;
                Some(serde_json::json!({
                    "name": name,
                    "size": served.body.len(),
                    "browser_download_url": format!("{base}{path}"),
                }))
            })
            .collect();
        assets.sort_by(|a, b| a["name"].as_str().cmp(&b["name"].as_str()));
        serde_json::json!({
            "tag_name": format!("v{GH_VERSION}"),
            "name": format!("GitHub CLI {GH_VERSION}"),
            "assets": assets,
        })
        .to_string()
        .into_bytes()
    }

    fn record(&self, line: &str) {
        let log = self.log.lock().unwrap_or_else(PoisonError::into_inner);
        if let Ok(mut file) = std::fs::OpenOptions::new().append(true).open(&*log) {
            let _ = writeln!(file, "{line}");
        }
    }
}

async fn handle(State(site): State<Arc<Site>>, request: Request) -> Response {
    let path = request.uri().path().to_owned();
    site.record(&format!("{} {path}", request.method()));
    if path == "/repos/cli/cli/releases/latest" {
        let host = request
            .headers()
            .get(header::HOST)
            .and_then(|value| value.to_str().ok())
            .unwrap_or("127.0.0.1");
        let body = site.latest(&format!("http://{host}"));
        return ([(header::CONTENT_TYPE, "application/json")], body).into_response();
    }
    match site.files.get(&path) {
        Some(served) => (
            [(header::CONTENT_TYPE, served.content_type)],
            served.body.clone(),
        )
            .into_response(),
        None => (StatusCode::NOT_FOUND, "Not Found").into_response(),
    }
}

/// The fake installer, serving one site on `127.0.0.1` until dropped.
pub struct FakeInstaller {
    url: String,
    log: PathBuf,
    shutdown: Option<oneshot::Sender<()>>,
    server: Option<JoinHandle<()>>,
}

impl FakeInstaller {
    /// Builds the site of `spec` and serves it on a free port.
    ///
    /// # Errors
    ///
    /// When the site cannot be built, or the port bound, or the server thread started.
    pub fn start(spec: &SiteSpec) -> Result<Self, SiteError> {
        Self::bind(spec, SocketAddr::from(([127, 0, 0, 1], 0)))
    }

    /// Builds the site of `spec` and serves it on `address`.
    ///
    /// # Errors
    ///
    /// When the site cannot be built, or the address bound, or the server thread started.
    pub fn bind(spec: &SiteSpec, address: SocketAddr) -> Result<Self, SiteError> {
        let site = Arc::new(Site::build(spec)?);
        let log = spec.root.join(REQUESTS_LOG);
        let listener = TcpListener::bind(address).map_err(io(format!("bind {address}")))?;
        listener
            .set_nonblocking(true)
            .map_err(io("set the listener non-blocking"))?;
        let url = format!(
            "http://{}",
            listener.local_addr().map_err(io("read the address"))?
        );
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_io()
            .build()
            .map_err(io("start the runtime"))?;
        let app = Router::new().fallback(handle).with_state(site);
        let (shutdown, stopped) = oneshot::channel::<()>();
        let server = std::thread::Builder::new()
            .name("fake-installer".to_owned())
            .spawn(move || {
                runtime.block_on(async move {
                    let listener = match tokio::net::TcpListener::from_std(listener) {
                        Ok(listener) => listener,
                        Err(error) => {
                            eprintln!("fake-installer: cannot listen: {error}");
                            return;
                        }
                    };
                    tokio::select! {
                        result = axum::serve(listener, app).into_future() => {
                            if let Err(error) = result {
                                eprintln!("fake-installer: {error}");
                            }
                        }
                        _ = stopped => {}
                    }
                });
            })
            .map_err(io("start the server thread"))?;
        Ok(Self {
            url,
            log,
            shutdown: Some(shutdown),
            server: Some(server),
        })
    }

    /// The base, `http://127.0.0.1:<port>`: the `install` frame's `base`.
    #[must_use]
    pub fn url(&self) -> &str {
        &self.url
    }

    /// Each request so far, `GET <path>`, in order.
    #[must_use]
    pub fn requests(&self) -> Vec<String> {
        std::fs::read_to_string(&self.log)
            .unwrap_or_default()
            .lines()
            .map(str::to_owned)
            .collect()
    }
}

impl Drop for FakeInstaller {
    fn drop(&mut self) {
        if let Some(shutdown) = self.shutdown.take() {
            let _ = shutdown.send(());
        }
        if let Some(server) = self.server.take() {
            let _ = server.join();
        }
    }
}
