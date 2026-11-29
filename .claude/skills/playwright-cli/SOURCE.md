# Source

Vendored on 2026-10-30 for the native Jarvis app (branch feat/native-app).

- Upstream: https://github.com/microsoft/playwright/tree/cdcef0bc92d35ae5a50fafd433fb5dcb633742dd/packages/playwright-core/src/tools/skills/playwright-cli
- Commit: cdcef0bc92d35ae5a50fafd433fb5dcb633742dd
- License: Apache-2.0 (LICENSE)
- Changes: removed the `allowed-tools` line, so playwright commands keep asking for permission; the install fallback adds a pinned project devDependency instead of a global `@latest`.
- 2026-10-31: the frontmatter `description` rewritten to say when to use it in this repo (folders and files), so it triggers on the work that arrives here; the body is unchanged.
