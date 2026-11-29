# A clean Linux desktop user (plan P5 Task 18 Step 4 (a), check C8): what `install.sh` meets on a new Ubuntu
# 24.04 desktop, with no developer tool. `ci/clean-linux/run.mjs` builds and runs it; the controller alone runs it.
#
# Here: an X server (xvfb, the desktop's display), a session bus (dbus-x11), curl, procps (a desktop's `pgrep`,
# which install.sh uses to quit a running Jarvis), and the GTK and WebKitGTK libraries every Ubuntu desktop ships
# (C8: the AppImage relies on the desktop's own, and a server image lacks them). A user `me` with a home.
#
# Not here, on purpose: git, the GitHub CLI, Claude Code and FUSE (no libfuse.so.2, and the container gets no
# /dev/fuse), so the AppImage must start the way install.sh's launcher starts it without FUSE. The build fails
# when one of them came in with another package.
FROM ubuntu:24.04@sha256:534baea6a22c03a63003dbc8dbe78fe34bc0d7e595d9a9dc9834884ff530eb55

RUN set -eux; \
    export DEBIAN_FRONTEND=noninteractive; \
    apt-get update; \
    apt-get install --yes --no-install-recommends \
      ca-certificates curl procps xvfb dbus-x11 xauth libgtk-3-0t64 libwebkit2gtk-4.1-0; \
    rm -rf /var/lib/apt/lists/*; \
    ! command -v git; \
    ! command -v gh; \
    ! command -v claude; \
    ! ls /lib/x86_64-linux-gnu/libfuse.so.2 /usr/lib/x86_64-linux-gnu/libfuse.so.2 2>/dev/null; \
    useradd --create-home --shell /bin/bash me

USER me
WORKDIR /home/me
