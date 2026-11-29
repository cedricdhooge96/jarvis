#!/bin/sh
# Installs Jarvis on a Mac with Apple silicon, or on Linux or WSL on x86_64 (board 2.2):
#
#   curl -fsSL <site>/install.sh | sh
#
# What it does, in order (plan P5, D8 and D9, the ruling P5-R4):
# 1. It finds this machine. Any other machine (an Intel Mac, ARM Linux) stops here.
# 2. It reads the release's SHA256SUMS from `<base>`, takes the one line of this machine's file
#    name (a full match, never a substring), and downloads that file from `<base>`. `<base>` is
#    https://github.com/<slug>/releases/latest/download: no API and no JSON. The slug is filled in
#    when the release and the install page publish this file.
# 3. It checks the download against that line with `sha256sum`, else `shasum -a 256`. No tool, no
#    SHA256SUMS, no line or a difference: it stops and changes nothing.
# 4. It installs with one move at the end: Mac to /Applications/Jarvis.app when the user can write
#    there, else ~/Applications/Jarvis.app; Linux and WSL to ~/.local/bin/Jarvis.AppImage with a
#    launcher in ~/.local/share/applications/jarvis.desktop. A Jarvis that runs is quit first. The
#    data folder is never touched. Then it starts Jarvis.
#
# It never runs as root. Only a process of this user whose command is the installed Jarvis is quit.
# Every download goes over HTTPS only, into a new private temp folder. The only other address it
# accepts is plain http on 127.0.0.1 or localhost (the tests). JARVIS_RELEASES (another release
# folder) and JARVIS_INSTALL_BASE (tests only) change `<base>`; the script then says the address.
# The whole body is one function called on the last line, so a cut download runs nothing.
# Tests: ci/install-sh.test.mjs.
set -eu

say() {
  printf '%s\n' "$*"
}

# Stops with the reason, before anything was changed: no Jarvis quit, nothing moved into place.
stop() {
  printf 'Stopped: %s\nNothing was changed.\n' "$*" >&2
  exit 1
}

# Stops with the reason and with what the state is now (a stop after Jarvis was asked to quit).
fail() {
  printf 'Stopped: %s\n' "$*" >&2
  exit 1
}

# On every exit. A Mac upgrade cut between its two renames (Ctrl-C) puts the old app back first,
# so the stage folder never takes the only copy with it.
cleanup() {
  if [ -n "${jarvis_tmp:-}" ]; then rm -rf "$jarvis_tmp"; fi
  if [ -n "${jarvis_stage:-}" ]; then
    if [ -d "$jarvis_stage/old.app" ] && [ ! -e "$jarvis_dest" ]; then
      mv "$jarvis_stage/old.app" "$jarvis_dest" || true
    fi
    rm -rf "$jarvis_stage"
  fi
}

# $1 as a regular expression that matches only itself.
regex_of() {
  printf '%s\n' "$1" | sed 's/[][\\.*^$+?(){}|]/\\&/g'
}

# $1 as one quoted argument of a desktop entry's Exec= line (Desktop Entry spec: `"`, `` ` ``,
# `$` and `\` escaped in the quotes, then `\` doubled for the string, then `%` as `%%`).
desktop_arg() {
  jarvis_arg=$(printf '%s\n' "$1" | sed -e 's/[\\"`$]/\\&/g' -e 's/\\/\\\\/g' -e 's/%/%%/g')
  printf '"%s"\n' "$jarvis_arg"
}

# $1 as a desktop entry string (`\` doubled).
desktop_string() {
  printf '%s\n' "$1" | sed 's/\\/\\\\/g'
}

# Whether $1 is an address this script may download from: under the release folder of this
# script's own repository over HTTPS, or plain http on this machine. No user part, query, `..` or
# other character that could point curl at another host.
url_ok() {
  case $1 in
    *[!A-Za-z0-9:/._~-]* | *..*) return 1 ;;
  esac
  if printf '%s\n' "$jarvis_slug" | grep -Eq '^[A-Za-z0-9-]+/[A-Za-z0-9_.-]+$'; then
    case $1 in
      "https://github.com/$jarvis_slug/releases/"*) return 0 ;;
    esac
  fi
  printf '%s\n' "$1" | grep -Eq '^http://(127\.0\.0\.1|localhost)(:[0-9]+)?/'
}

# Downloads $1 to the file $2. HTTPS only (TLS 1.2 or newer, redirects HTTPS only), never -k;
# plain http only for an address on this machine, which url_ok has checked. `-q` (first) skips
# ~/.curlrc, so no line there can weaken these flags; a proxy still works through the
# `https_proxy` variable, which curl reads without a curlrc.
fetch() {
  url_ok "$1" || stop "the address $1 is not a Jarvis release on GitHub."
  case $1 in
    http://*)
      curl -q --proto '=http,https' --proto-redir '=https' --tlsv1.2 -fsSL -o "$2" "$1"
      ;;
    *)
      curl -q --proto '=https' --proto-redir '=https' --tlsv1.2 -fsSL -o "$2" "$1"
      ;;
  esac
}

# The SHA-256 of the file $1, by the tool this machine has (C9: GNU or uutils sha256sum on
# Linux, shasum on the Mac). Only the plain form `<tool> <file>`, which each of them prints as
# `<hash>  <file>`.
sum_of() {
  if command -v sha256sum >/dev/null 2>&1; then
    jarvis_out=$(sha256sum "$1")
  else
    jarvis_out=$(shasum -a 256 "$1")
  fi
  printf '%s\n' "${jarvis_out%% *}"
}

# Whether a process of this user runs whose command (argv[0], then its arguments) matches the
# anchored pattern $1. Only Jarvis itself: a `tail -f` or an editor of the file does not match.
runs() {
  pgrep -u "$jarvis_uid" -f "$1" >/dev/null 2>&1
}

# Waits up to 15 seconds until no process matches the pattern $1.
wait_gone() {
  jarvis_tries=0
  while runs "$1"; do
    jarvis_tries=$((jarvis_tries + 1))
    if [ "$jarvis_tries" -gt 15 ]; then
      fail "Jarvis did not quit. Quit Jarvis, then run the command again. The installed Jarvis was not changed."
    fi
    sleep 1
  done
}

# Whether this Linux can mount an AppImage (FUSE 2). Without it the launcher and the start use
# APPIMAGE_EXTRACT_AND_RUN=1, which needs no FUSE.
has_fuse2() {
  [ -e /dev/fuse ] || return 1
  for jarvis_dir in /lib /usr/lib /lib64 /usr/lib64 /lib/x86_64-linux-gnu /usr/lib/x86_64-linux-gnu; do
    if [ -e "$jarvis_dir/libfuse.so.2" ]; then return 0; fi
  done
  return 1
}

install_mac() {
  # The folder for a user who can write /Applications (D9); else ~/Applications.
  system_apps=/Applications
  if [ -d "$system_apps" ] && [ -w "$system_apps" ]; then
    jarvis_apps=$system_apps
  else
    jarvis_apps=$HOME/Applications
  fi
  jarvis_dest=$jarvis_apps/Jarvis.app
  say "Installing to $jarvis_dest"
  # The installed app and its folder are readable by every user of the Mac (/Applications).
  umask 022
  mkdir -p "$jarvis_apps"
  # The new app is unpacked beside its place, so the move into place is one rename.
  jarvis_stage=$(mktemp -d "$jarvis_apps/.jarvis-install.XXXXXX")
  tar -xzf "$jarvis_tmp/$jarvis_name" -C "$jarvis_stage" || stop "the download could not be unpacked into $jarvis_apps."
  [ -d "$jarvis_stage/Jarvis.app" ] || stop "the download holds no Jarvis.app."
  # A program of the installed bundle (the app or its engine) as a process's command means
  # Jarvis runs.
  jarvis_running="^$(regex_of "$jarvis_dest")/Contents/MacOS/[^/ ]+( |\$)"
  if runs "$jarvis_running"; then
    say "Quitting the running Jarvis…"
    osascript -e 'quit app "Jarvis"' >/dev/null 2>&1 || true
    wait_gone "$jarvis_running"
  fi
  # The old app goes into the stage folder; cleanup puts it back if the next rename never comes.
  if [ -e "$jarvis_dest" ] || [ -L "$jarvis_dest" ]; then
    mv "$jarvis_dest" "$jarvis_stage/old.app" || fail "the old Jarvis could not be moved aside. It is still in $jarvis_apps."
  fi
  if ! mv "$jarvis_stage/Jarvis.app" "$jarvis_dest"; then
    if [ -e "$jarvis_stage/old.app" ]; then mv "$jarvis_stage/old.app" "$jarvis_dest" || true; fi
    fail "Jarvis could not be moved into $jarvis_apps. The old Jarvis, if there was one, is back in place."
  fi
  rm -rf "$jarvis_stage"
  jarvis_stage=
  say "Starting Jarvis…"
  open "$jarvis_dest" </dev/null >/dev/null 2>&1 || say "Jarvis did not start. Open it from $jarvis_apps."
}

install_linux() {
  jarvis_bin=$HOME/.local/bin
  jarvis_dest=$jarvis_bin/Jarvis.AppImage
  jarvis_launchers=$HOME/.local/share/applications
  jarvis_icons=$HOME/.local/share/icons
  chmod 700 "$jarvis_tmp/$jarvis_name"
  # The icon for the launcher, from inside the checked AppImage. It needs no FUSE; without an icon
  # the launcher still works.
  jarvis_icon=
  if (cd "$jarvis_tmp" && "./$jarvis_name" --appimage-extract '*.png') </dev/null >/dev/null 2>&1; then
    for jarvis_png in "$jarvis_tmp"/squashfs-root/*.png; do
      if [ -f "$jarvis_png" ]; then
        jarvis_icon=$jarvis_png
        break
      fi
    done
  fi
  if has_fuse2; then
    jarvis_exec=$(desktop_arg "$jarvis_dest")
    jarvis_extract=
  else
    jarvis_exec="env APPIMAGE_EXTRACT_AND_RUN=1 $(desktop_arg "$jarvis_dest")"
    jarvis_extract=1
  fi
  # A folder in the place of a file would take the file inside it on the move.
  for jarvis_place in "$jarvis_dest" "$jarvis_launchers/jarvis.desktop"; do
    if [ -d "$jarvis_place" ]; then stop "$jarvis_place is a folder. Move it away, then run the command again."; fi
  done
  say "Installing to $jarvis_dest"
  # The install folders get the usual modes (755); only the temp folder stays private.
  umask 022
  mkdir -p "$jarvis_bin" "$jarvis_launchers"
  # The new copy goes beside its place first, so the move into place is one rename.
  jarvis_stage=$(mktemp -d "$jarvis_bin/.jarvis-install.XXXXXX")
  cp "$jarvis_tmp/$jarvis_name" "$jarvis_stage/Jarvis.AppImage" || stop "the download could not be copied into $jarvis_bin (is the disk full?)."
  chmod 755 "$jarvis_stage/Jarvis.AppImage"
  {
    say "[Desktop Entry]"
    say "Type=Application"
    say "Name=Jarvis"
    say "Comment=Runs coding agents on your repositories"
    say "Exec=$jarvis_exec"
    if [ -n "$jarvis_icon" ]; then say "Icon=$(desktop_string "$jarvis_icons/jarvis.png")"; fi
    say "Terminal=false"
    say "Categories=Development;"
  } >"$jarvis_stage/jarvis.desktop" || stop "the launcher could not be written (is the disk full?)."
  chmod 644 "$jarvis_stage/jarvis.desktop"
  # The installed AppImage as a process's command (the launcher and the start both run it so).
  jarvis_running="^$(regex_of "$jarvis_dest")( |\$)"
  if command -v pgrep >/dev/null 2>&1 && runs "$jarvis_running"; then
    say "Quitting the running Jarvis…"
    pkill -u "$jarvis_uid" -f "$jarvis_running" >/dev/null 2>&1 || true
    wait_gone "$jarvis_running"
  fi
  mv "$jarvis_stage/Jarvis.AppImage" "$jarvis_dest" || fail "Jarvis could not be moved into $jarvis_bin. The installed Jarvis, if there was one, was not changed."
  mv "$jarvis_stage/jarvis.desktop" "$jarvis_launchers/jarvis.desktop" || say "The launcher could not be written. Start Jarvis with $jarvis_dest."
  # The icon is not needed to run Jarvis: a failure here is no stop.
  if [ -n "$jarvis_icon" ]; then
    if mkdir -p "$jarvis_icons" && cp "$jarvis_icon" "$jarvis_icons/jarvis.png"; then
      chmod 644 "$jarvis_icons/jarvis.png" || true
    fi
  fi
  rm -rf "$jarvis_stage"
  jarvis_stage=
  if [ -z "${DISPLAY:-}${WAYLAND_DISPLAY:-}" ]; then
    say "No display found. Start Jarvis from your app menu."
    return 0
  fi
  say "Starting Jarvis…"
  if [ -n "$jarvis_extract" ]; then
    (cd "$HOME" && APPIMAGE_EXTRACT_AND_RUN=1 nohup "$jarvis_dest" </dev/null >/dev/null 2>&1 &)
  else
    (cd "$HOME" && nohup "$jarvis_dest" </dev/null >/dev/null 2>&1 &)
  fi
}

main() {
  umask 077
  jarvis_tmp=
  jarvis_stage=
  jarvis_dest=
  trap cleanup EXIT
  trap 'exit 1' HUP INT TERM

  # Never as root (plan P5, "No root"): a `sudo` install is owned by root, and Jarvis, run as the
  # user, could never update it.
  jarvis_uid=$(id -u)
  if [ "$jarvis_uid" = 0 ]; then
    stop "do not run this with sudo or as root. Run it as yourself."
  fi

  # Filled in when the release and the install page publish this file (plan P5, D21).
  jarvis_slug='__JARVIS_SLUG__'
  jarvis_base=${JARVIS_INSTALL_BASE:-${JARVIS_RELEASES:-https://github.com/$jarvis_slug/releases/latest/download}}
  jarvis_base=${jarvis_base%/}
  if [ -n "${JARVIS_INSTALL_BASE:-}${JARVIS_RELEASES:-}" ]; then
    say "Installing from $jarvis_base"
  fi
  url_ok "$jarvis_base/SHA256SUMS" || stop "the address $jarvis_base is not a Jarvis release on GitHub."

  jarvis_s=$(uname -s)
  jarvis_m=$(uname -m)
  jarvis_kind=
  case $jarvis_s in
    Darwin)
      # A shell under Rosetta says x86_64 on Apple silicon; the hardware says arm64.
      if [ "$jarvis_m" = arm64 ] || [ "$(sysctl -n hw.optional.arm64 2>/dev/null || true)" = 1 ]; then
        jarvis_kind=mac
        jarvis_system="macOS (Apple silicon)"
        jarvis_file='Jarvis_[0-9]+\.[0-9]+\.[0-9]+_aarch64\.app\.tar\.gz'
      fi
      ;;
    Linux)
      case $jarvis_m in
        x86_64 | amd64)
          jarvis_kind=linux
          jarvis_system="Linux (x86_64)"
          case $(uname -r) in
            *[Mm]icrosoft*) jarvis_system="WSL (x86_64)" ;;
          esac
          jarvis_file='Jarvis_[0-9]+\.[0-9]+\.[0-9]+_amd64\.AppImage'
          ;;
      esac
      ;;
  esac
  if [ -z "$jarvis_kind" ]; then
    say "Jarvis does not run on this machine ($jarvis_s $jarvis_m)." >&2
    stop "Jarvis needs a Mac with Apple silicon, or Linux or WSL on x86_64. On Windows, use install.ps1."
  fi
  if ! command -v sha256sum >/dev/null 2>&1 && ! command -v shasum >/dev/null 2>&1; then
    stop "this machine has no sha256sum or shasum to check the download."
  fi
  command -v curl >/dev/null 2>&1 || stop "this machine has no curl."

  jarvis_tmp=$(mktemp -d)
  fetch "$jarvis_base/SHA256SUMS" "$jarvis_tmp/SHA256SUMS" || stop "the release's checksums could not be read from $jarvis_base/SHA256SUMS."
  # One line `<sha-256>  <name>` (or ` *<name>`) whose name is this machine's file, in full.
  jarvis_line="^[0-9a-f]{64} [ *]$jarvis_file\$"
  jarvis_count=$(grep -cE "$jarvis_line" "$jarvis_tmp/SHA256SUMS" || true)
  [ "$jarvis_count" = 1 ] || stop "the release's checksums have $jarvis_count lines for this machine's file, not one."
  jarvis_entry=$(grep -E "$jarvis_line" "$jarvis_tmp/SHA256SUMS")
  jarvis_want=$(printf '%s\n' "$jarvis_entry" | cut -c1-64)
  jarvis_name=$(printf '%s\n' "$jarvis_entry" | cut -c67-)
  jarvis_version=${jarvis_name#Jarvis_}
  jarvis_version=${jarvis_version%%_*}

  say "Jarvis v$jarvis_version for $jarvis_system"
  printf 'Downloading… '
  if ! fetch "$jarvis_base/$jarvis_name" "$jarvis_tmp/$jarvis_name"; then
    say "failed"
    stop "the download of $jarvis_name did not finish."
  fi
  say "done"
  printf 'Checking the download… '
  jarvis_got=$(sum_of "$jarvis_tmp/$jarvis_name" || true)
  if [ "$jarvis_got" != "$jarvis_want" ]; then
    say "failed"
    stop "the download does not match the release's checksum."
  fi
  say "ok"

  "install_$jarvis_kind"
  say "Done. Jarvis updates itself from now on."
}

main "$@"
