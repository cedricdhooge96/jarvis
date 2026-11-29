//! The helper builds a bundle carries: `serve --helpers-dir <dir>` holds `<target>/jarvis-engine`,
//! the one place a `wsl` and an `ssh` host's install takes its build from.

use std::io::Read as _;
use std::path::{Path, PathBuf};

/// What making sure of a host's helper did, when its helper is this build now.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Installed {
    /// The helper there was this build already.
    Kept,
    /// This build was installed over what was there.
    Uploaded,
}

/// A machine a helper is built for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Target {
    /// `x86_64-unknown-linux-musl`, a `wsl` host's too.
    LinuxX64,
    /// `aarch64-unknown-linux-musl`.
    LinuxArm64,
    /// `x86_64-apple-darwin`.
    MacX64,
    /// `aarch64-apple-darwin`.
    MacArm64,
}

impl Target {
    /// The target of a machine whose `uname -sm` printed `uname`.
    ///
    /// # Errors
    /// Why there is no build for it, for the host row.
    pub fn of_uname(uname: &str) -> Result<Self, String> {
        match uname.trim() {
            "Linux x86_64" => Ok(Self::LinuxX64),
            "Linux aarch64" => Ok(Self::LinuxArm64),
            "Darwin x86_64" => Ok(Self::MacX64),
            "Darwin arm64" => Ok(Self::MacArm64),
            windows
                if ["Windows_NT", "MINGW", "MSYS", "CYGWIN"]
                    .iter()
                    .any(|name| windows.starts_with(name)) =>
            {
                Err("SSH hosts on Windows come in phase 4".to_owned())
            }
            other => Err(format!("no helper is built for {other}")),
        }
    }

    /// The Rust target triple, which names the build's folder.
    #[must_use]
    pub fn triple(self) -> &'static str {
        match self {
            Self::LinuxX64 => "x86_64-unknown-linux-musl",
            Self::LinuxArm64 => "aarch64-unknown-linux-musl",
            Self::MacX64 => "x86_64-apple-darwin",
            Self::MacArm64 => "aarch64-apple-darwin",
        }
    }

    /// Whether a file that starts with `magic` is an executable of this target's format: ELF, or
    /// 64-bit Mach-O in either byte order. A placeholder is neither, and each reads the other as
    /// no build.
    fn takes(self, magic: [u8; 4]) -> bool {
        match self {
            Self::LinuxX64 | Self::LinuxArm64 => magic == *b"\x7fELF",
            Self::MacX64 | Self::MacArm64 => {
                magic == [0xFE, 0xED, 0xFA, 0xCF] || magic == [0xCF, 0xFA, 0xED, 0xFE]
            }
        }
    }
}

/// The folder of the helper builds. The default holds none: the bare binary's, with no
/// `--helpers-dir`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct HelpersDir {
    /// The folder, of `<target triple>/jarvis-engine`.
    pub path: PathBuf,
}

impl HelpersDir {
    /// The build of `target`: its file, when that is real by the target's magic. A dev build
    /// carries a placeholder in its place.
    #[must_use]
    pub fn build_of(&self, target: Target) -> Option<PathBuf> {
        if self.path.as_os_str().is_empty() {
            return None;
        }
        let build = self.path.join(target.triple()).join("jarvis-engine");
        magic_of(&build)
            .is_some_and(|magic| target.takes(magic))
            .then_some(build)
    }
}

/// The first four bytes of `file`, when it has them.
fn magic_of(file: &Path) -> Option<[u8; 4]> {
    let mut magic = [0_u8; 4];
    std::fs::File::open(file)
        .and_then(|mut file| file.read_exact(&mut magic))
        .ok()?;
    Some(magic)
}

#[cfg(test)]
mod tests {
    use std::fs;

    use tempfile::TempDir;

    use super::{HelpersDir, Target};

    const ELF: &[u8] = b"\x7fELF\x02\x01\x01";
    const MACH_O_ARM64: &[u8] = &[0xCF, 0xFA, 0xED, 0xFE, 0x0C, 0x00, 0x00, 0x01];
    const MACH_O_BIG_ENDIAN: &[u8] = &[0xFE, 0xED, 0xFA, 0xCF, 0x01, 0x00, 0x00, 0x0C];
    const PLACEHOLDER: &[u8] = b"missing";

    /// A helpers folder whose `target` build is `bytes`.
    fn holding(target: Target, bytes: &[u8]) -> (TempDir, HelpersDir) {
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path().join(target.triple());
        fs::create_dir_all(&folder).unwrap();
        fs::write(folder.join("jarvis-engine"), bytes).unwrap();
        let helpers = HelpersDir {
            path: dir.path().to_path_buf(),
        };
        (dir, helpers)
    }

    #[test]
    fn of_uname_maps_the_four_machines_to_their_builds() {
        for (uname, target, triple) in [
            (
                "Linux x86_64",
                Target::LinuxX64,
                "x86_64-unknown-linux-musl",
            ),
            (
                "Linux aarch64",
                Target::LinuxArm64,
                "aarch64-unknown-linux-musl",
            ),
            ("Darwin x86_64", Target::MacX64, "x86_64-apple-darwin"),
            ("Darwin arm64", Target::MacArm64, "aarch64-apple-darwin"),
        ] {
            assert_eq!(Target::of_uname(uname), Ok(target), "{uname}");
            assert_eq!(target.triple(), triple);
        }
    }

    #[test]
    fn of_uname_reads_a_windows_machine_as_a_later_phase() {
        for uname in [
            "Windows_NT x",
            "MINGW64",
            "MINGW64_NT-10.0-22631 x86_64",
            "MSYS_NT-10.0-22631 x86_64",
            "CYGWIN_NT-10.0-22631 x86_64",
        ] {
            assert_eq!(
                Target::of_uname(uname),
                Err("SSH hosts on Windows come in phase 4".to_owned()),
                "{uname}"
            );
        }
    }

    #[test]
    fn of_uname_names_any_other_machine() {
        let error = Target::of_uname("FreeBSD amd64").unwrap_err();
        assert!(error.contains("FreeBSD amd64"), "{error}");
        let error = Target::of_uname("Linux riscv64").unwrap_err();
        assert!(error.contains("Linux riscv64"), "{error}");
    }

    #[test]
    fn a_mach_o_file_passes_for_a_mac_target_in_either_order() {
        for bytes in [MACH_O_ARM64, MACH_O_BIG_ENDIAN] {
            let (dir, helpers) = holding(Target::MacArm64, bytes);
            assert_eq!(
                helpers.build_of(Target::MacArm64),
                Some(dir.path().join("aarch64-apple-darwin/jarvis-engine"))
            );
        }
    }

    #[test]
    fn an_elf_file_passes_for_a_linux_target() {
        let (dir, helpers) = holding(Target::LinuxX64, ELF);
        assert_eq!(
            helpers.build_of(Target::LinuxX64),
            Some(dir.path().join("x86_64-unknown-linux-musl/jarvis-engine"))
        );
    }

    #[test]
    fn a_placeholder_is_no_build() {
        for target in [Target::LinuxArm64, Target::MacArm64] {
            let (_dir, helpers) = holding(target, PLACEHOLDER);
            assert_eq!(helpers.build_of(target), None);
        }
    }

    #[test]
    fn the_other_format_is_no_build() {
        let (_dir, helpers) = holding(Target::LinuxArm64, MACH_O_ARM64);
        assert_eq!(helpers.build_of(Target::LinuxArm64), None);
        let (_dir, helpers) = holding(Target::MacX64, ELF);
        assert_eq!(helpers.build_of(Target::MacX64), None);
    }

    #[test]
    fn a_file_too_short_for_a_magic_and_a_missing_file_are_no_build() {
        let (_dir, helpers) = holding(Target::LinuxX64, b"\x7fE");
        assert_eq!(helpers.build_of(Target::LinuxX64), None);
        assert_eq!(helpers.build_of(Target::LinuxArm64), None);
    }

    #[test]
    fn no_folder_holds_no_build_whatever_the_working_directory_has() {
        assert_eq!(HelpersDir::default().build_of(Target::LinuxX64), None);
    }
}
