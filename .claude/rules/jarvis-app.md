---
paths: ["engine/**", "shell/**", "ui/**", "fixtures/**", "Cargo.toml"]
---

Load the `jarvis-app` skill first. It wins where the others differ.

Then load, by folder:

- `rust-best-practices` for `engine/` and `shell/`;
- `tauri-v2` for `shell/`;
- `vercel-react-best-practices`, `tailwind-css`, `vite` and `vitest` for `ui/`, `vercel-composition-patterns` for `ui/src/components/` (see `ui-components.md`), and `design-system-patterns` for `ui/src/index.css` and the primitives' recipes (tokens);
- `domain-driven-design` and `implementing-domain-driven-design` for `engine/src/domain/`, `engine/src/protocol/`, `ui/src/model/` and `ui/src/store/`.

## Versions and docs

- Rust is pinned in `rust-toolchain.toml` to the exact latest stable (Rust has no LTS). `rust-version` in the root `Cargo.toml` equals it (major.minor), and `shell/` and `engine/` inherit it. Bump them together and deliberately, never one alone.
- Node is on the LTS line: `.nvmrc` and `engines` in `ui/package.json`.
- Before using a crate or npm API that the repo does not already use, look it up with the context7 MCP: `resolve-library-id`, then the docs tool. context7 is a project-scoped plugin (`.claude/settings.json`).

## Subagents

Subagents inherit no skills, and a path rule fires only once they read a matching file. Every dispatch prompt for work in these folders names the skills above that apply, so the implementer loads them before the first edit.
