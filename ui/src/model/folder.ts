/**
 * A folder as the HUD shows it (board 5.10: "~/Repositories/api/.claude/worktrees/gh-15"): a home folder on Linux or
 * macOS (`/home/<user>`, `/Users/<user>`, `/root`) reads as `~`; any other path stays whole. Words only: what the
 * engine runs with is the full path.
 */
const HOME = /^(?:\/home\/[^/]+|\/Users\/[^/]+|\/root)(?=\/|$)/;

/** The path with its home folder as `~`. */
export function homeShort(path: string): string {
  return path.replace(HOME, "~");
}
