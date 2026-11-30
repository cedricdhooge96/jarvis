# Third-party files

The files in this repository that come from other people, with each source and licence. The rest of
the repository is under the MIT licence in `LICENSE`.

`scripts/fresh-repo.mjs` reads the table below. A row marked `out` stays out of the public
repository. A row marked `in` must match files, and its notice must be there. When a licence does
not let a file be given out again, or the licence cannot be found, the row is `out`.

The licences were read on 2026-11-27: each vendored `LICENSE` is the same text as the upstream one
at the pinned commit (the two Vercel rows: the upstream README, as the note says).

| Files | What | Source | Licence | Notice | In or out |
| --- | --- | --- | --- | --- | --- |
| `.claude/skills/design-system-patterns/**` | an agent skill, its description changed (`SOURCE.md`) | wshobson/agents at 7e2fb559 | MIT | `.claude/skills/design-system-patterns/LICENSE` | in |
| `.claude/skills/domain-driven-design/**` | an agent skill, its description changed | ciembor/agent-rules-books at 802595f1 | MIT | `.claude/skills/domain-driven-design/LICENSE` | in |
| `.claude/skills/implementing-domain-driven-design/**` | an agent skill, its description changed | ciembor/agent-rules-books at 802595f1 | MIT | `.claude/skills/implementing-domain-driven-design/LICENSE` | in |
| `.claude/skills/playwright-cli/**` | an agent skill, changed as `SOURCE.md` says | microsoft/playwright at cdcef0bc | Apache-2.0 | `.claude/skills/playwright-cli/LICENSE` | in |
| `.claude/skills/rust-best-practices/**` | an agent skill, its description changed | apollographql/skills at 13ff4573 | MIT | `.claude/skills/rust-best-practices/LICENSE` | in |
| `.claude/skills/tailwind-css/**` | an agent skill, its description changed | paulrberg/agent-skills at a6664a3b | MIT | `.claude/skills/tailwind-css/LICENSE` | in |
| `.claude/skills/vercel-composition-patterns/**` | an agent skill, changed as `SOURCE.md` says | vercel-labs/agent-skills at 1a2c79d4 | MIT (the upstream README and the skill's frontmatter; upstream has no `LICENSE` file, so the notice says so and holds the MIT text, Copyright Vercel, Inc.) | `.claude/skills/vercel-composition-patterns/LICENSE` | in |
| `.claude/skills/vercel-react-best-practices/**` | an agent skill, changed as `SOURCE.md` says | vercel-labs/agent-skills at dc8367e6 | MIT (as the row above) | `.claude/skills/vercel-react-best-practices/LICENSE` | in |
| `.claude/skills/vite/**` | an agent skill, generated from the Vite docs | antfu/skills at d02c4845 | MIT | `.claude/skills/vite/LICENSE` | in |
| `.claude/skills/vitest/**` | an agent skill, generated from the Vitest docs | antfu/skills at 8886fe2d | MIT | `.claude/skills/vitest/LICENSE` | in |
| `site/fonts/chakra-petch-*.woff2` | the Chakra Petch font, Latin, as the npm package ships it | @fontsource/chakra-petch 5.3.0 | OFL-1.1 | `site/fonts/chakra-petch-LICENSE.txt` | in |
| `site/fonts/orbitron-*.woff2` | the Orbitron font, Latin, as the npm package ships it | @fontsource/orbitron 5.3.0 | OFL-1.1 | `site/fonts/orbitron-LICENSE.txt` | in |
| `site/fonts/share-tech-mono-*.woff2` | the Share Tech Mono font, Latin, as the npm package ships it (Reserved Font Name "Share") | @fontsource/share-tech-mono 5.3.0 | OFL-1.1 | `site/fonts/share-tech-mono-LICENSE.txt` | in |
| `ui/public/clips/*.mp4` | the HUD's spoken lines, made by this project with a text-to-speech model (voice `bm_daniel`) | the Kokoro-82M v1.0 model (onnx-community/Kokoro-82M-v1.0-ONNX) | Apache-2.0 (the model; the clips are its output) | none | in |

## Fonts: the rule

The font files are exactly as their `@fontsource` package ships them, beside each family's OFL text.
Never subset, rename or convert a font in this repository: the OFL's Reserved Font Name (Share Tech
Mono reserves "Share") covers a changed copy. A font task that needs a changed file picks a font with
no reserved name.

## Checked, and made here

- `shell/icons/**`: made by this project from `shell/icons/source/app-icon.svg` and
  `tray-template.svg`, with `tauri icon`.
- `.claude/skills/tauri-v2/**`: an agent skill written by this project from the Tauri crates and
  docs; `SOURCE.md` says where each fact comes from.
- `fixtures/github-prs/settings.png`: a 4×4 test image made by this project.
- The HUD's fonts in `ui/` come from the `@fontsource` npm packages at build time; the
  repository holds no copy of them.
