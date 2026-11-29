import { describe, expect, test } from "vitest";
import { homeShort } from "./folder";

describe("homeShort (board 5.10: the folder as ~/…)", () => {
  test("a Linux or macOS home folder reads as ~", () => {
    expect(homeShort("/home/me/Repositories/api/.claude/worktrees/gh-15")).toBe("~/Repositories/api/.claude/worktrees/gh-15");
    expect(homeShort("/Users/me/code/api")).toBe("~/code/api");
    expect(homeShort("/root/code")).toBe("~/code");
    expect(homeShort("/home/me")).toBe("~");
  });

  test("any other folder stays as it is", () => {
    expect(homeShort("/srv/clones/api")).toBe("/srv/clones/api");
    expect(homeShort("/home")).toBe("/home");
    expect(homeShort("/homes/me/api")).toBe("/homes/me/api");
    expect(homeShort("C:\\Users\\me\\code")).toBe("C:\\Users\\me\\code");
  });
});
