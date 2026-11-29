#!/usr/bin/env bash
# The Linux build tools the `helpers-linux` job needs and GitHub's own ubuntu runner lacks: musl-tools
# (the x86_64 musl helper), and zig with cargo-zigbuild (the aarch64 musl helper: `ring` and `cc`
# need a C cross compiler there, and zig is one). A tool already on the runner is left alone, so on
# a runner whose image bakes them in (ci/runners/linux/Dockerfile in the private repository) this
# script only prints their versions. The pins below are the image's, and ci/workflows.test.mjs
# checks that the two files name the same ones. Each download is checked against its SHA-256
# before it is unpacked. Needs sudo for /usr/local/bin and apt, as the hosted runner has.
set -euo pipefail

ZIG_VERSION=0.16.0
ZIG_SHA256=70e49664a74374b48b51e6f3fdfbf437f6395d42509050588bd49abe52ba3d00
CARGO_ZIGBUILD_VERSION=0.24.0
CARGO_ZIGBUILD_WHEEL=https://files.pythonhosted.org/packages/73/90/bc789e096dc52e83eabfd0ae3fd5a272f17561098302a3188553ace93b25/cargo_zigbuild-0.24.0-py3-none-manylinux_2_5_x86_64.manylinux1_x86_64.whl
CARGO_ZIGBUILD_SHA256=484412e39e4c6039474535ce97ee75a22bab22d58233056f8ec8a8f9034bb957

# Where the tools go, and the command that writes there: a test points both at a folder of its own.
BIN_DIR="${INSTALL_BIN_DIR:-/usr/local/bin}"
OPT_DIR="${INSTALL_OPT_DIR:-/opt}"
SUDO="${INSTALL_SUDO-sudo}"

if [ "${1:-}" = "--print-pins" ]; then
  printf '%s\n' "ZIG_VERSION=$ZIG_VERSION" "ZIG_SHA256=$ZIG_SHA256" \
    "CARGO_ZIGBUILD_VERSION=$CARGO_ZIGBUILD_VERSION" "CARGO_ZIGBUILD_WHEEL=$CARGO_ZIGBUILD_WHEEL" \
    "CARGO_ZIGBUILD_SHA256=$CARGO_ZIGBUILD_SHA256"
  exit 0
fi

if ! command -v musl-gcc > /dev/null; then
  echo "musl-gcc is not on this runner: installing musl-tools"
  $SUDO apt-get update
  $SUDO apt-get install --yes --no-install-recommends musl-tools
fi

if ! command -v zig > /dev/null || ! command -v cargo-zigbuild > /dev/null; then
  [ "$(uname -m)" = x86_64 ] || { echo "::error::the pinned zig and cargo-zigbuild are x86_64 builds, this runner is $(uname -m)"; exit 1; }
  work=$(mktemp -d "${RUNNER_TEMP:-${TMPDIR:-/tmp}}/linux-tools.XXXXXX")
  trap 'rm -rf "$work"' EXIT
fi

if ! command -v zig > /dev/null; then
  echo "zig is not on this runner: installing $ZIG_VERSION"
  curl --proto '=https' --tlsv1.2 -fsSL -o "$work/zig.tar.xz" \
    "https://ziglang.org/download/${ZIG_VERSION}/zig-x86_64-linux-${ZIG_VERSION}.tar.xz"
  echo "${ZIG_SHA256}  $work/zig.tar.xz" | sha256sum -c -
  $SUDO mkdir -p "$OPT_DIR/zig" "$BIN_DIR"
  $SUDO tar -xJf "$work/zig.tar.xz" -C "$OPT_DIR/zig" --strip-components=1
  $SUDO ln -sf "$OPT_DIR/zig/zig" "$BIN_DIR/zig"
fi

if ! command -v cargo-zigbuild > /dev/null; then
  echo "cargo-zigbuild is not on this runner: installing $CARGO_ZIGBUILD_VERSION"
  curl --proto '=https' --tlsv1.2 -fsSL -o "$work/cargo-zigbuild.whl" "$CARGO_ZIGBUILD_WHEEL"
  echo "${CARGO_ZIGBUILD_SHA256}  $work/cargo-zigbuild.whl" | sha256sum -c -
  # A wheel is a zip that holds the one binary (python3, which every Ubuntu image has, reads it).
  python3 -I -c 'import sys, zipfile; sys.stdout.buffer.write(zipfile.ZipFile(sys.argv[1]).read(sys.argv[2]))' \
    "$work/cargo-zigbuild.whl" "cargo_zigbuild-${CARGO_ZIGBUILD_VERSION}.data/scripts/cargo-zigbuild" > "$work/cargo-zigbuild"
  $SUDO install -m 755 "$work/cargo-zigbuild" "$BIN_DIR/cargo-zigbuild"
fi

command -v musl-gcc zig cargo-zigbuild
zig version
