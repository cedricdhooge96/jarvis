# Source

Vendored on 2026-11-01 for the native Jarvis app (branch feat/native-app). The user asked for proper tokens, so that colours and spacing change in one place, and for an outside skill where the repo had no guidance.

- Upstream: https://github.com/wshobson/agents/tree/7e2fb559cf4b824b27f1fec49fe88f7511066d26/plugins/ui-design/skills/design-system-patterns
- Commit: 7e2fb559cf4b824b27f1fec49fe88f7511066d26
- License: MIT (see LICENSE)
- Changes:
  - The description says when to use it in this repo.
  - The pointer to the details names the parts that apply.
  - Not vendored: `references/component-architecture.md` (generic React patterns; vercel-composition-patterns covers this repo) and `references/theming-architecture.md` (theme switching; the HUD has one theme).
  - No `allowed-tools` upstream.
- Read in full before vendoring. It has no commands, network calls or agent instructions; its only links are documentation links.
