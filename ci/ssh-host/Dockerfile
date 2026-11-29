# The real `ssh` host of the on-demand try (`JARVIS_ACCEPTANCE=ssh`, design 2026-11-09 remote §6,
# R3): sshd, `git` and `gh` on Ubuntu 24.04, a user `me` with a login shell. `ci/ssh-host/run.mjs`
# builds and runs it; the controller alone runs either, never an implementer or CI.
#
# Nothing secret is in the image (R21): no host key (the entrypoint makes this run's), no
# authorized key (the harness passes this run's public key at start), no `claude` and no login.
# `run.mjs up` bind-mounts the user's `claude` and `gh` login files into `/home/me` (or, with
# `--copy`, the controller copies them into the volume there), and `run.mjs down` removes the
# container and that volume.
#
# `claude` is the native build, the user's own binary copied in. Node is here for the Workers: a
# profile's dev server and tests run on the clone's host (`node server.js`, `node --test`). amd64
# only: the PC and the pins are x86_64. Each pin is at least two weeks older than the day it was set (2026-11-09).
FROM ubuntu:24.04@sha256:534baea6a22c03a63003dbc8dbe78fe34bc0d7e595d9a9dc9834884ff530eb55

# `gh`: the self-hosted runner image's pin. procps for the cut's `pkill`, tini to
# reap what the `claude` daemon leaves.
ARG GH_VERSION=2.102.0
ARG GH_SHA256=7e54a307f90afdc59796c325ec0c49fb09e6c18537727207a8ac7513584ea5b0
RUN set -eux; \
    export DEBIAN_FRONTEND=noninteractive; \
    apt-get update; \
    apt-get install --yes --no-install-recommends \
      openssh-server git ca-certificates curl procps tini xz-utils; \
    curl -fsSL -o /tmp/gh.deb \
      "https://github.com/cli/cli/releases/download/v${GH_VERSION}/gh_${GH_VERSION}_linux_amd64.deb"; \
    echo "${GH_SHA256}  /tmp/gh.deb" | sha256sum -c -; \
    apt-get install --yes /tmp/gh.deb; \
    rm -f /tmp/gh.deb; \
    rm -rf /var/lib/apt/lists/*; \
    rm -f /etc/ssh/ssh_host_*; \
    mkdir -p /run/sshd /etc/ssh/authorized_keys; \
    command -v sshd git gh tini pkill

# Node 24 LTS (the repository's `.nvmrc`), the official linux-x64 tarball, its hash from the
# release's SHASUMS256.txt. Linked into /usr/local/bin, which every PATH holds, a login shell's too.
ARG NODE_VERSION=24.22.1
ARG NODE_SHA256=6c172a9ab6718f7b801fb5a7bd486af2ee5e32758086a04b84fcce2aa77095e6
RUN set -eux; \
    curl -fsSL -o /tmp/node.tar.xz \
      "https://nodejs.org/dist/v${NODE_VERSION}/node-v${NODE_VERSION}-linux-x64.tar.xz"; \
    echo "${NODE_SHA256}  /tmp/node.tar.xz" | sha256sum -c -; \
    mkdir -p /opt/node; \
    tar -xJf /tmp/node.tar.xz -C /opt/node --strip-components=1; \
    rm -f /tmp/node.tar.xz; \
    ln -s /opt/node/bin/node /opt/node/bin/npm /opt/node/bin/npx /usr/local/bin/; \
    node --version

# `me`: the uid and gid of the user who runs `up` (`run.mjs` passes them), so the bound 0600 login
# files read; the base image's `ubuntu` (uid 1000) goes first, so no other name holds that uid.
# A login shell, and `*` for a password, which sshd reads as "no password" where useradd's `!`
# reads as a locked account it refuses even a key for. `~/.local/bin` exists before the first
# login, as skel's `.profile` puts it on PATH only then: the helper's `--login-env` finds `claude`
# there (R23). `~/.claude` and `~/.config/gh` are me's before the binds land in them. An empty
# volume mounted at `/home/me` starts as a copy of this folder.
ARG ME_UID=1000
ARG ME_GID=1000
RUN set -eux; \
    if id ubuntu >/dev/null 2>&1; then userdel --remove ubuntu; fi; \
    groupadd --gid "${ME_GID}" --non-unique me; \
    useradd --uid "${ME_UID}" --gid "${ME_GID}" --non-unique --create-home --shell /bin/bash me; \
    usermod --password '*' me; \
    install -d -o me -g me -m 755 /home/me/.local /home/me/.local/bin /home/me/Repositories /home/me/.config; \
    install -d -o me -g me -m 700 /home/me/.claude /home/me/.config/gh

# Key auth only, for `me` only, from the one key file the entrypoint writes. A link that goes
# silent ends server-side within 45 s, so a lost helper does not linger. The drop-in comes first in
# Ubuntu's sshd_config, and sshd keeps the first value it reads.
RUN set -eux; \
    printf '%s\n' \
      'PasswordAuthentication no' \
      'KbdInteractiveAuthentication no' \
      'PermitRootLogin no' \
      'PubkeyAuthentication yes' \
      'AuthorizedKeysFile /etc/ssh/authorized_keys/%u' \
      'AllowUsers me' \
      'ClientAliveInterval 15' \
      'ClientAliveCountMax 3' \
      > /etc/ssh/sshd_config.d/10-jarvis.conf

# An ssh session's environment comes from the login shell, not from ENV: no `claude` update
# replaces the copied binary mid-run.
RUN printf 'export DISABLE_AUTOUPDATER=1\n' > /etc/profile.d/jarvis.sh

COPY --chmod=755 entrypoint.sh /usr/local/bin/entrypoint.sh

EXPOSE 22
ENTRYPOINT ["/usr/bin/tini", "--", "/usr/local/bin/entrypoint.sh"]
