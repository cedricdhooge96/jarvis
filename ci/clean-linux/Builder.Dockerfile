# The builder of the clean Linux harness (`ci/clean-linux/run.mjs`): the release's Linux bundle step in the same Ubuntu
# 24.04 as GitHub's ubuntu-24.04 runner, which the release workflow builds the AppImage on. An AppImage carries the
# build machine's libraries, so it must be built on 24.04 (glibc 2.39) to start on a clean 24.04 desktop.
#
# Only what release.yml's `bundle-linux` job needs: its apt list (Tauri's build packages and `file`), Node as its
# `.nvmrc` says, rustup (the job's `rustup toolchain install` then installs the toolchain `rust-toolchain.toml` names).
# `curl`, `git`, `xz-utils` and `ca-certificates` are what a tauri build's downloads (linuxdeploy, its plugins) and
# cargo's git sources use. The base is the digest `Dockerfile` and `ci/ssh-host/Dockerfile` pin, at least two weeks old.
FROM ubuntu:24.04@sha256:534baea6a22c03a63003dbc8dbe78fe34bc0d7e595d9a9dc9834884ff530eb55

RUN set -eux; \
    export DEBIAN_FRONTEND=noninteractive; \
    apt-get update; \
    apt-get install --yes --no-install-recommends \
      build-essential pkg-config file \
      libwebkit2gtk-4.1-dev libxdo-dev libssl-dev libayatana-appindicator3-dev librsvg2-dev \
      ca-certificates curl git xz-utils; \
    rm -rf /var/lib/apt/lists/*

# Node 24 (`.nvmrc`), copied from the Node image the release server of `run.mjs` uses (Debian 12, glibc 2.36: it runs here).
COPY --from=node:24.22.1-bookworm-slim@sha256:be8204d4bd327363357f532187b752ff62759c31bedf98e9e18fc08c9cbd605c /usr/local/bin/node /usr/local/bin/node
COPY --from=node:24.22.1-bookworm-slim@sha256:be8204d4bd327363357f532187b752ff62759c31bedf98e9e18fc08c9cbd605c /usr/local/lib/node_modules /usr/local/lib/node_modules
RUN set -eux; \
    ln -s ../lib/node_modules/npm/bin/npm-cli.js /usr/local/bin/npm; \
    ln -s ../lib/node_modules/npm/bin/npx-cli.js /usr/local/bin/npx; \
    node --version; npm --version

# rustup only, in /opt/rustup/bin (the pin of the CI runner's own image); the toolchain goes where `run.mjs` points
# RUSTUP_HOME, into its docker volume.
ARG RUSTUP_VERSION=1.29.1
ARG RUSTUP_SHA256=dda7234360b7f578ca8b0ddcb80145646fa61a67c1720a5abc7051b35c9fcb71
RUN set -eux; \
    curl -fsSL -o /tmp/rustup-init \
      "https://static.rust-lang.org/rustup/archive/${RUSTUP_VERSION}/x86_64-unknown-linux-gnu/rustup-init"; \
    echo "${RUSTUP_SHA256}  /tmp/rustup-init" | sha256sum -c -; \
    chmod +x /tmp/rustup-init; \
    CARGO_HOME=/opt/rustup RUSTUP_HOME=/tmp/rustup-home \
      /tmp/rustup-init -y --no-modify-path --default-toolchain none --profile minimal; \
    rm -rf /tmp/rustup-init /tmp/rustup-home; \
    /opt/rustup/bin/rustup --version
