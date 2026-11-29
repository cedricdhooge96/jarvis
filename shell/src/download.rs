//! Saving an attachment the HUD's `<a download href="blob:…">` hands over (Ruling 10e).
//!
//! wry cancels a download when the webview has no download handler (`wry-0.57.1`
//! `src/wkwebview/navigation.rs:82-88`), so the main window gets [`on_download`]. It saves into
//! the user's download folder under the name the page suggested, made safe for a file system and
//! never over an existing file.

use std::path::{Path, PathBuf};

use tauri::webview::DownloadEvent;
use tauri::{Manager, Runtime, Url, Webview};

use crate::window::{debug_dev_url, is_app_url};

/// The longest file name, in bytes, that the common file systems take (APFS, ext4, NTFS).
const MAX_NAME_BYTES: usize = 255;

/// The name a file saves under when the suggestion leaves nothing usable.
const FALLBACK_NAME: &str = "download";

/// The folder under the home folder that takes downloads when the system names none.
const HOME_DOWNLOADS: &str = "Downloads";

/// Characters Windows refuses in a file name; `/` and `\` never get this far.
const REFUSED: &[char] = &['<', '>', ':', '"', '|', '?', '*'];

/// Windows device names, which a file may not be called whatever its extension.
const DEVICE_NAMES: &[&str] = &[
    "CON", "PRN", "AUX", "NUL", "COM1", "COM2", "COM3", "COM4", "COM5", "COM6", "COM7", "COM8",
    "COM9", "LPT1", "LPT2", "LPT3", "LPT4", "LPT5", "LPT6", "LPT7", "LPT8", "LPT9",
];

/// A suggested file name made safe to save: only its last path part (so no separator and no
/// `..` survives), the characters a file system refuses and control characters as `_`, no
/// leading dot (no hidden file) and no trailing dot or space (Windows drops them), a Windows
/// device name prefixed with `_`, and [`FALLBACK_NAME`] when nothing is left. A name over
/// [`MAX_NAME_BYTES`] is cut on a character boundary, before its extension, and loses a trailing
/// dot or space the cut leaves.
#[must_use]
pub fn safe_file_name(suggested: &str) -> String {
    let last = suggested.rsplit(['/', '\\']).next().unwrap_or_default();
    let replaced: String = last
        .chars()
        .map(|c| {
            if c.is_control() || REFUSED.contains(&c) {
                '_'
            } else {
                c
            }
        })
        .collect();
    let trimmed = replaced
        .trim_start_matches(|c: char| c == '.' || c.is_whitespace())
        .trim_end_matches(|c: char| c == '.' || c.is_whitespace());
    if trimmed.is_empty() {
        return FALLBACK_NAME.to_owned();
    }
    let stem = trimmed.split('.').next().unwrap_or_default();
    let name = if DEVICE_NAMES
        .iter()
        .any(|device| device.eq_ignore_ascii_case(stem))
    {
        format!("_{trimmed}")
    } else {
        trimmed.to_owned()
    };
    let (stem, extension) = split_extension(&name);
    // The cut may land on a space, which Windows would drop again: trim after it as before it (a
    // dot cannot end a cut: the cut stem is followed by its extension, and an extension cut alone
    // holds no other dot). The name starts with neither, so something is left.
    fit(stem, extension)
        .trim_end_matches(|c: char| c == '.' || c.is_whitespace())
        .to_owned()
}

/// `name` as its stem and its last extension with the dot (`("runs.tar", ".gz")`), or the
/// whole name and nothing when it has none.
fn split_extension(name: &str) -> (&str, &str) {
    match name.rfind('.') {
        Some(dot) if dot > 0 => name.split_at(dot),
        _ => (name, ""),
    }
}

/// `stem` then `tail`, with `stem` cut on a character boundary so the whole takes at most
/// [`MAX_NAME_BYTES`]; a `tail` that alone is too long is cut with it.
fn fit(stem: &str, tail: &str) -> String {
    let joined = format!("{stem}{tail}");
    if joined.len() <= MAX_NAME_BYTES {
        return joined;
    }
    if tail.len() >= MAX_NAME_BYTES {
        return joined[..joined.floor_char_boundary(MAX_NAME_BYTES)].to_owned();
    }
    let room = MAX_NAME_BYTES - tail.len();
    format!("{}{tail}", &stem[..stem.floor_char_boundary(room)])
}

/// `dir/name`, or, when `exists` says that is taken, `dir/<stem> (n)<.ext>` with the smallest
/// free `n` from 1: a download never overwrites a file. The number goes before the last
/// extension, and the stem gives way so the name stays within [`MAX_NAME_BYTES`].
pub fn unique_destination(dir: &Path, name: &str, exists: impl Fn(&Path) -> bool) -> PathBuf {
    let first = dir.join(name);
    if !exists(&first) {
        return first;
    }
    let (stem, extension) = split_extension(name);
    let mut n = 1_u64;
    loop {
        let candidate = dir.join(fit(stem, &format!(" ({n}){extension}")));
        if !exists(&candidate) {
            return candidate;
        }
        n += 1;
    }
}

/// The main window's download handler. A download is saved only when it is one of the HUD's
/// own blobs ([`is_app_url`]); its destination is the user's download folder, under the
/// suggested name wry put in `destination`, made safe and unique.
pub fn on_download<R: Runtime>(webview: &Webview<R>, event: DownloadEvent<'_>) -> bool {
    match event {
        DownloadEvent::Requested { url, destination } => {
            let Some(dir) = download_dir_for(webview, &url, debug_dev_url(webview.config())) else {
                return false;
            };
            let suggested = destination
                .file_name()
                .map(|name| name.to_string_lossy().into_owned())
                .unwrap_or_default();
            // The home fallback may not exist yet; a named folder that is gone is not made again.
            let dir = match ready_folder(&dir, Path::is_dir, |path| std::fs::create_dir_all(path)) {
                Ok(dir) => dir,
                Err(reason) => {
                    log::warn!("refused a download of {url}: {reason}");
                    return false;
                }
            };
            *destination = unique_destination(dir, &safe_file_name(&suggested), Path::exists);
            log::info!("saving {url} to {}", destination.display());
            true
        }
        DownloadEvent::Finished { url, path, success } => {
            // macOS reports no path (wry's API limit): the `Requested` line names it.
            if success {
                log::info!("saved {url} to {path:?}");
            } else {
                log::warn!("could not save {url} (to {path:?})");
            }
            true
        }
        _ => true,
    }
}

/// The user's download folder, when `url` is the HUD's own blob; else why not, logged.
fn download_dir_for<R: Runtime>(
    webview: &Webview<R>,
    url: &Url,
    dev_url: Option<&Url>,
) -> Option<DownloadDir> {
    if url.scheme() != "blob" || !is_app_url(url, dev_url) {
        log::warn!("refused a download of {url}: not one of the HUD's own files");
        return None;
    }
    let path = webview.path();
    let dir = download_dir(path.download_dir().ok(), path.home_dir().ok());
    if dir.is_none() {
        log::warn!("refused a download of {url}: no download folder and no absolute home folder");
    }
    dir
}

/// The folder a download saves into, and whose it is.
#[derive(Debug, PartialEq, Eq)]
enum DownloadDir {
    /// The folder the system names: the user's, so never made again when it is gone.
    Named(PathBuf),
    /// `Downloads` under the home folder, made the first time it is used.
    HomeFallback(PathBuf),
}

/// The folder a download saves into: the one the system names, else `Downloads` under the home
/// folder. Linux names one only in `user-dirs.dirs`, which a session without a desktop (WSL, a
/// bare window manager) does not have; refusing there would lose every saved file. A home that
/// is no absolute path (`HOME=.`) is none: it would save under the app's working folder.
fn download_dir(named: Option<PathBuf>, home: Option<PathBuf>) -> Option<DownloadDir> {
    named.map(DownloadDir::Named).or_else(|| {
        home.filter(|home| home.is_absolute())
            .map(|home| DownloadDir::HomeFallback(home.join(HOME_DOWNLOADS)))
    })
}

/// `dir` ready to take a file, or why not. Only the home fallback is made (`make`, with its
/// parents): a named folder that is gone (an unmounted drive on macOS or Windows) refuses the
/// download, since making it again would put the file on the mount point unseen.
fn ready_folder(
    dir: &DownloadDir,
    is_dir: impl Fn(&Path) -> bool,
    make: impl FnOnce(&Path) -> std::io::Result<()>,
) -> Result<&Path, String> {
    match dir {
        DownloadDir::Named(path) if is_dir(path) => Ok(path),
        DownloadDir::Named(path) => Err(format!(
            "the download folder {} is not there",
            path.display()
        )),
        DownloadDir::HomeFallback(path) => match make(path) {
            Ok(()) => Ok(path),
            Err(error) => Err(format!(
                "could not make the download folder {} ({error})",
                path.display()
            )),
        },
    }
}

#[cfg(test)]
mod tests {
    use std::path::{Path, PathBuf};

    use super::{DownloadDir, download_dir, ready_folder, safe_file_name, unique_destination};

    #[test]
    fn the_folder_the_system_names_wins() {
        let named = PathBuf::from("/home/u/Saved");
        assert_eq!(
            download_dir(Some(named.clone()), Some(PathBuf::from("/home/u"))),
            Some(DownloadDir::Named(named))
        );
    }

    #[test]
    fn with_no_named_folder_downloads_go_under_home() {
        // Absolute on this OS: `/home/u` is not on Windows, which wants a drive.
        let home = std::env::temp_dir().join("u");
        assert_eq!(
            download_dir(None, Some(home.clone())),
            Some(DownloadDir::HomeFallback(home.join("Downloads")))
        );
    }

    #[test]
    fn with_neither_there_is_no_folder() {
        assert_eq!(download_dir(None, None), None);
    }

    #[test]
    fn a_relative_home_is_no_fallback() {
        // `HOME=.` would save under the app's working folder.
        for home in [".", "home/u", ""] {
            assert_eq!(
                download_dir(None, Some(PathBuf::from(home))),
                None,
                "{home:?}"
            );
        }
    }

    #[test]
    fn a_named_folder_that_is_there_takes_the_download_and_nothing_is_made() {
        let named = DownloadDir::Named(PathBuf::from("/Volumes/Data/Downloads"));
        assert_eq!(
            ready_folder(&named, |_| true, |_| panic!("a named folder is never made")),
            Ok(Path::new("/Volumes/Data/Downloads"))
        );
    }

    #[test]
    fn a_named_folder_that_is_gone_refuses_the_download_and_is_not_made_again() {
        // An unmounted drive: making the folder again would save onto the mount point.
        let named = DownloadDir::Named(PathBuf::from("/Volumes/Data/Downloads"));
        assert_eq!(
            ready_folder(
                &named,
                |_| false,
                |_| panic!("a named folder is never made")
            ),
            Err("the download folder /Volumes/Data/Downloads is not there".to_owned())
        );
    }

    #[test]
    fn the_home_fallback_is_made_when_it_is_not_there_yet() {
        let fallback = DownloadDir::HomeFallback(PathBuf::from("/home/u/Downloads"));
        let made = std::cell::RefCell::new(Vec::new());
        let ready = ready_folder(
            &fallback,
            |_| false,
            |dir| {
                made.borrow_mut().push(dir.to_path_buf());
                Ok(())
            },
        );
        assert_eq!(
            (ready, made.into_inner()),
            (
                Ok(Path::new("/home/u/Downloads")),
                vec![PathBuf::from("/home/u/Downloads")]
            )
        );
    }

    #[test]
    fn a_home_fallback_that_cannot_be_made_says_what_failed() {
        let fallback = DownloadDir::HomeFallback(PathBuf::from("/home/u/Downloads"));
        let refused = ready_folder(
            &fallback,
            |_| false,
            |_| {
                Err(std::io::Error::new(
                    std::io::ErrorKind::PermissionDenied,
                    "permission denied",
                ))
            },
        );
        assert_eq!(
            refused,
            Err(
                "could not make the download folder /home/u/Downloads (permission denied)"
                    .to_owned()
            )
        );
    }

    #[test]
    fn a_plain_name_is_kept() {
        assert_eq!(safe_file_name("runs.csv"), "runs.csv");
        assert_eq!(safe_file_name("résumé v2.pdf"), "résumé v2.pdf");
    }

    #[test]
    fn a_path_keeps_only_its_last_part() {
        assert_eq!(safe_file_name("../../etc/passwd"), "passwd");
        assert_eq!(safe_file_name("..\\..\\Windows\\win.ini"), "win.ini");
        assert_eq!(safe_file_name("/Users/reviewer-a/shot.png"), "shot.png");
    }

    #[test]
    fn a_name_that_is_only_traversal_or_empty_becomes_download() {
        for name in ["", "  ", ".", "..", "../", "a/..", "...", "/"] {
            assert_eq!(safe_file_name(name), "download", "{name:?}");
        }
    }

    #[test]
    fn characters_a_file_system_refuses_are_replaced() {
        assert_eq!(
            safe_file_name("a<b>c:d\"e|f?g*h\u{7}.txt"),
            "a_b_c_d_e_f_g_h_.txt"
        );
        assert_eq!(safe_file_name(".hidden"), "hidden");
        assert_eq!(safe_file_name("notes.md. . "), "notes.md");
        assert_eq!(safe_file_name("CON.txt"), "_CON.txt");
        assert_eq!(safe_file_name("lpt1"), "_lpt1");
    }

    fn taken(names: &[&str]) -> impl Fn(&Path) -> bool {
        let taken: Vec<PathBuf> = names
            .iter()
            .map(|name| Path::new("/dl").join(name))
            .collect();
        move |path| taken.iter().any(|name| name == path)
    }

    #[test]
    fn a_free_name_is_used_as_it_is() {
        assert_eq!(
            unique_destination(Path::new("/dl"), "shot.png", taken(&[])),
            Path::new("/dl/shot.png")
        );
    }

    #[test]
    fn an_existing_file_is_never_overwritten() {
        assert_eq!(
            unique_destination(Path::new("/dl"), "shot.png", taken(&["shot.png"])),
            Path::new("/dl/shot (1).png")
        );
        assert_eq!(
            unique_destination(
                Path::new("/dl"),
                "shot.png",
                taken(&["shot.png", "shot (1).png"])
            ),
            Path::new("/dl/shot (2).png")
        );
    }

    #[test]
    fn the_number_goes_before_the_last_extension() {
        assert_eq!(
            unique_destination(Path::new("/dl"), "runs.tar.gz", taken(&["runs.tar.gz"])),
            Path::new("/dl/runs.tar (1).gz")
        );
        assert_eq!(
            unique_destination(Path::new("/dl"), "README", taken(&["README"])),
            Path::new("/dl/README (1)")
        );
    }

    #[test]
    fn a_long_name_is_cut_to_255_bytes_keeping_its_extension() {
        let name = safe_file_name(&format!("{}.pdf", "a".repeat(300)));
        assert_eq!(name.len(), 255);
        assert!(name.ends_with("a.pdf"), "{name}");
    }

    #[test]
    fn a_long_name_cut_at_a_space_does_not_end_in_one() {
        // No extension: the 255-byte cut lands on the space after 254 `a`s, which Windows drops.
        let name = safe_file_name(&format!("{} {}", "a".repeat(254), "b".repeat(10)));
        assert_eq!(name, "a".repeat(254));
        // An extension too long to keep whole is cut with the name: here on the space inside it.
        let name = safe_file_name(&format!("x.{} {}", "c".repeat(252), "d".repeat(10)));
        assert_eq!(name, format!("x.{}", "c".repeat(252)));
    }

    #[test]
    fn a_long_multi_byte_name_is_cut_on_a_character_boundary() {
        // `é` is two bytes: 200 of them and the extension are 404 bytes.
        let name = safe_file_name(&format!("{}.png", "é".repeat(200)));
        assert!(name.len() <= 255, "{} bytes", name.len());
        assert_eq!(
            name.len(),
            254,
            "the largest whole number of characters: 125 `é`s and `.png`"
        );
        assert!(name.ends_with("é.png"), "{name}");
    }

    #[test]
    fn a_numbered_long_name_stays_within_255_bytes() {
        let name = safe_file_name(&format!("{}.pdf", "a".repeat(300)));
        let numbered = unique_destination(Path::new("/dl"), &name, |path| {
            path == Path::new("/dl").join(&name)
        });
        let file_name = numbered.file_name().unwrap().to_str().unwrap();
        assert_eq!(file_name.len(), 255);
        assert!(file_name.ends_with("a (1).pdf"), "{file_name}");
    }

    #[test]
    fn a_traversal_attempt_stays_in_the_folder() {
        let name = safe_file_name("../../.ssh/authorized_keys");
        assert_eq!(
            unique_destination(Path::new("/dl"), &name, taken(&[])),
            Path::new("/dl/authorized_keys")
        );
    }
}
