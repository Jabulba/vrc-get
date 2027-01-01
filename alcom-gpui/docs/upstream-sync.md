# Sync the GPUI fork with upstream

Keep the fork's `master` at the same commit as `upstream/master`. The fork's
default branch, `native/gpui`, contains the interface and its integration
changes. Merge upstream into that branch to preserve the history people
have already cloned.

## Check the remotes

Run the commands from the repository root in one Bash session. Stop if a
command fails. Finish or set aside any work in progress before switching
branches. Local notes can stay untracked.

```bash
git status --short --branch
git remote -v
```

`origin` should fetch from and push to `Jabulba/vrc-get`. Use `upstream`
only to fetch from `vrc-get/vrc-get`. In a new clone, add it once
with `git remote add -t master upstream https://github.com/vrc-get/vrc-get.git`.

```bash
git fetch --no-tags origin
git fetch --no-tags upstream
base=$(git rev-parse upstream/master)
git log --oneline "origin/master..$base"
```

## Fast-forward master

If the clone has no local `master`, run `git branch --track master origin/master`
once. Both copies of `master` must be at or behind the upstream commit.
The commands switch back to GPUI after updating `master`.

```bash
git merge-base --is-ancestor master "$base" &&
git merge-base --is-ancestor origin/master "$base" &&
git switch master &&
git merge --ff-only "$base" &&
git switch native/gpui &&
echo "Local master matches $base"
```

If you don't see the confirmation, stop. Inspect any commits specific to
the fork with `git log --oneline "$base..master"` and
`git log --oneline "$base..origin/master"`. Preserve that work on a
separate branch. Avoid resets and force pushes.

## Merge into GPUI

```bash
test "$(git branch --show-current)" = native/gpui &&
git merge --ff-only origin/native/gpui &&
git log --first-parent --oneline origin/native/gpui..HEAD &&
git log --oneline "HEAD..$base"
```

The first log shows the local commits a push would publish. The second
shows incoming upstream commits. If the second log is empty, skip the
merge. You can still publish `master` alone.

If the fast-forward fails, inspect both histories with
`git log --left-right --oneline origin/native/gpui...HEAD` and reconcile
them before continuing.

```bash
git merge --no-ff --no-commit "$base"
```

If Git reports conflicts, list them with `git diff --name-only --diff-filter=U`.
Resolve and stage each file by name. Use `git merge --abort` to cancel a
pending merge. Check the changes the fork would carry on top of upstream.

```bash
git diff --cached --stat "$base" -- . ':(exclude)alcom-gpui/**'
```

Keep the fork notice above upstream's README and the [GPUI workflow](../../.github/workflows/ci-gpui.yml)
separate from upstream's release jobs. Check whether upstream now covers
either change in `vrc-get-vpm` before keeping a local patch. One reads a
user package manifest without registering it. The other saves Unity editor
paths as plain text and reads older quoted paths.

## Test the merged code

GPUI uses its own Cargo workspace and lockfile. Check the [build requirements](../packaging/README.md#build-requirements),
then run the same Rust checks as the Linux job. On macOS, add
`--features gpui_platform/runtime_shaders` to the test command as CI does.

```bash
(
  set -e
  cd alcom-gpui
  cargo fmt --all -- --check
  cargo clippy --workspace --all-targets --locked -- -D warnings
  cargo test --workspace --locked --no-fail-fast
)
```

If Cargo needs to update the lockfile after an upstream dependency change,
run `cargo check --workspace` inside `alcom-gpui`. Review and stage only
`alcom-gpui/Cargo.lock` for that update, then repeat the locked checks.
On Linux with the reference fonts and Mesa installed, run
`(cd alcom-gpui && tests/visual/run.sh)` to compare the approved windows.

After the checks pass, review the staged merge. Commit it on `native/gpui`.

```bash
git status --short --branch
git diff --cached --stat
test "$(git branch --show-current)" = native/gpui &&
test "$(git rev-parse --verify MERGE_HEAD)" = "$base" &&
git diff --exit-code &&
git commit -m "chore(gpui): merge upstream master at $(git rev-parse --short "$base")"
```

## Publish when ready

The two pushes are independent. The first sends the exact upstream commit
to the fork. The second publishes all local GPUI commits. If a push fails
because someone else pushed first, fetch again and review the new commits.

```bash
test "$(git rev-parse master)" = "$base" &&
git push origin refs/heads/master:refs/heads/master
```

```bash
gpui=$(git rev-parse native/gpui)
git merge-base --is-ancestor "$base" "$gpui" &&
git push origin refs/heads/native/gpui:refs/heads/native/gpui
```

A push that advances `native/gpui` starts the GPUI workflow. Look up the run
for that exact commit on the fork. If the list is empty, check again once
GitHub has queued the run.

```bash
gh run list --repo Jabulba/vrc-get --workflow ci-gpui.yml --event push \
  --branch native/gpui --commit "$gpui" --limit 1 --json status,conclusion,url
```

Open the run and verify all three test jobs and five package jobs. They
cover Linux, Windows and macOS. The [CI notes](../packaging/README.md#what-ci-checks)
explain how to inspect a screenshot failure. Fix failures on `native/gpui`
and check the new commit. The workflow discards the packages after testing.
