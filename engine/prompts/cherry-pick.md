Cherry-pick the merged PR {merged} onto {branch}. You already run in your own worktree under the clone: the session started in it. Never call EnterWorktree or make another worktree. Never call AskUserQuestion; this session has no user.

An earlier cherry-pick PR: {resume}

You have no GitHub access: no `gh` login, no token, and git cannot push from this session. Never push, never open a pull request, and never write to GitHub. Commit the cherry-pick on a branch from origin/{branch} in your worktree: Jarvis pushes it and opens the cherry-pick PR onto {branch} with the reviewers {reviewers}. Never merge it.

Your last message holds the PR text above your last line: its first line 'Title: <the PR title>', then the PR body. {pr_template}

Your last line is 'READY: <short commit SHA>' of the cherry-pick commit. When you cannot cherry-pick it, end with 'BLOCKED: <reason>' instead.
