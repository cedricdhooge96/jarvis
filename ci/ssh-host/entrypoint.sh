#!/bin/sh
# The ssh host's start (ci/ssh-host/Dockerfile): this run's host keys, this run's one authorized
# key from AUTHORIZED_KEY (a public key: `run.mjs up` passes it), then sshd as a daemon and a
# sleep in front. sshd is not the container's main process, so the try's cut (`run.mjs cut`, a
# `pkill -x sshd`) ends every session and leaves the container and its Workers running, and
# `run.mjs restore` starts sshd again.
set -eu

: "${AUTHORIZED_KEY:?run.mjs up passes this run's public key as AUTHORIZED_KEY}"

ssh-keygen -A
umask 022
printf '%s\n' "$AUTHORIZED_KEY" > /etc/ssh/authorized_keys/me
chmod 644 /etc/ssh/authorized_keys/me
mkdir -p /run/sshd
/usr/sbin/sshd
exec sleep infinity
