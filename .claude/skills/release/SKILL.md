---
name: release
description: Release the Jarvis app. Dispatches release.yml on main with a bump (patch, minor, major, none) or an exact version, watches the run to its end and reports the release URL. Only when the user types /release; never call it yourself, and never as a step of other work.
argument-hint: "[minor|patch|major|none|x.y.z] [skip-app-check]"
disable-model-invocation: true
---

# Release the app

A release is one dispatch of `.github/workflows/release.yml` from main. The workflow does the rest:
its `bump` job checks that main's newest `app` run is green, bumps the app version, commits
"App version x.y.z" and pushes it to main, and later jobs tag, build, sign and publish that commit.
The design and the retry rules are in the workflow's header comment and in `docs/dev-env.md`
("A release").

What the user typed after the command: `$ARGUMENTS`

## 1. Read the request

- `minor`, `patch` or `major`: the bump. `none`: release the committed version as it is (the retry
  of a run whose version commit is on main already). `x.y.z` (three numbers): the exact new version.
- `skip-app-check` anywhere: pass `skip_app_check=true`. Only when the user wrote it.
- No argument: ask once which bump (the workflow's default is `minor`), and stop until they answer.
- Anything else: say what you read, and stop. Never guess a version.

## 2. Say what will happen, then dispatch

First refuse while another release run is queued or running: the dispatch would wait behind it,
then bump on top of its version commit, which is rarely what the user meant. List them:

```bash
gh run list --workflow release.yml --limit 20 --json status,url,createdAt --jq '.[] | select(.status != "completed")'
```

Any line: name the run, say it must end first, and stop. Otherwise say in one line what you
dispatch ("bump minor from main"). Never compute the new version yourself: the workflow does, and
its `bump` job says it (step 3). Dispatch with the bump, or with the exact version alone (it wins
over the default bump; with `bump=none` the workflow refuses it):

```bash
gh workflow run release.yml --ref main -f bump=<bump>                      # a bump, or none
gh workflow run release.yml --ref main -f version=<x.y.z>                  # an exact version
# add -f skip_app_check=true only when the user asked for it
```

`gh workflow run` prints the run's URL; its last path part is the run id. If it printed none, find
the run: `gh run list --workflow release.yml --event workflow_dispatch --limit 1 --json databaseId,url,createdAt`,
and check that its `createdAt` is after the dispatch.

## 3. Say which version it releases

The `bump` job takes about a minute. Wait for it (a foreground loop, at most 8 minutes), then read
its log line `the release builds <sha>, App version <x.y.z>`:

```bash
for i in $(seq 48); do
  job=$(gh run view <run id> --json jobs --jq '.jobs[] | select(.name == "bump") | "\(.databaseId) \(.status) \(.conclusion)"')
  case "$job" in *" completed "*) break ;; esac
  sleep 10
done
echo "$job"
gh run view --job "${job%% *}" --log | grep -o 'the release builds .*'
```

Tell the user the version and the commit. If the `bump` job failed, go to step 5 with its error
(`gh run view --job <job id> --log-failed | tail -n 20`).

## 4. Watch it to the end

A release takes about an hour, and a foreground Bash call stops at 10 minutes. Start the watch
with `run_in_background: true` and wait for its notification; do not poll it in the meantime:

```bash
gh run watch <run id> --exit-status --compact --interval 60
```

## 5. Report

- Passed: read the release with `gh release view v<version> --json url,isDraft,tagName` (the
  version from step 3) and give its URL. It must not be a draft.
- Failed: name the failed job and its last error lines
  (`gh run view <run id> --log-failed | tail -n 40`). Then say how to go on, and do it only when
  the user asks:
  - The `bump` job failed (a red app run, main moved, a version that is taken): nothing was
    pushed. Fix the cause and run `/release` again. If it says the committed version is not
    released yet (no tag, or tagged and not published), finish that one first: re-run its failed
    run, or `/release none`. If it says nothing is new since the last release, there is nothing
    to release; an exact version releases the same code anyway, only when the user asks for it.
  - A later job failed: `gh run rerun <run id> --failed` keeps the bumped commit. After a fix
    commit on main, release with a new bump: a tag is final.

## Never

- Never dispatch without the user's `/release`, never push, tag or edit a release by hand, and
  never re-run a run the user did not ask to re-run.
- Never write the repository's owner or name into a file: `gh` reads it from the clone.
