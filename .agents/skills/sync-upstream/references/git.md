# Git and validation steps for a GPUI sync

Keep the fork's `master` at the same commit as `upstream/master`. The fork's
default branch, `native/gpui`, contains the interface and its integration
changes. Merge upstream into that branch to preserve the history people
have already cloned.

## Check the remotes

Run the commands from the repository root in one Bash session, or restore
the saved commit IDs between calls. Stop if a command fails. Before switching
branches, check for pending merges, staged changes and local edits. If they
could enter the merge or be overwritten, finish the comparison and report
the conflict before proceeding. Leave notes such as `next_steps.txt` untracked.

```bash
git status --short --branch
git remote -v
```

Verify that `origin` fetches from and pushes to `Jabulba/vrc-get`. Fetch
from `vrc-get/vrc-get` via `upstream`. Never push there. If the remote is
missing in a new clone, add it once for a sync with
`git remote add -t master upstream https://github.com/vrc-get/vrc-get.git`.
For an audit alone, leave the remote configuration intact.

```bash
git fetch --no-tags origin
git fetch --no-tags upstream
target=$(git rev-parse --verify refs/remotes/upstream/master)
git log --oneline "origin/master..$target"
```

Return to the [comparison and UI review](../SKILL.md#capture-the-change-before-merging)
before advancing any branch. Confirm the comparison used this same
`target`. Stop here for a review-only request.

## Fast-forward master

If the clone has no local `master`, run `git branch --track master origin/master`
once. Both copies of `master` must be at or behind the upstream commit.
The commands switch back to GPUI after updating `master`.

```bash
git merge-base --is-ancestor master "$target" &&
git merge-base --is-ancestor origin/master "$target" &&
git switch master &&
git merge --ff-only "$target" &&
git switch native/gpui &&
echo "Local master matches $target"
```

If you don't see the confirmation, stop. Inspect any commits specific to
the fork with `git log --oneline "$target..master"` and
`git log --oneline "$target..origin/master"`. Report divergent work before
changing it. Avoid resets and force pushes.

## Merge into GPUI

```bash
test "$(git branch --show-current)" = native/gpui &&
git merge --ff-only origin/native/gpui &&
git log --first-parent --oneline origin/native/gpui..HEAD &&
git log --oneline "HEAD..$target"
```

The first log shows the local commits a push would publish. The second
shows incoming upstream commits. If the second log is empty, skip the
merge and its commit. Finish any outstanding GPUI work for the saved range.

If the fast-forward fails, inspect both histories with
`git log --left-right --oneline origin/native/gpui...HEAD` and reconcile
them before continuing.

```bash
git merge --no-ff --no-commit "$target"
```

If Git reports conflicts, list them with `git diff --name-only --diff-filter=U`.
Resolve and stage each file by name. Use `git merge --abort` to cancel a
pending merge. Check the changes the fork would carry on top of upstream.

```bash
git diff --cached --stat "$target" -- . ':(exclude)alcom-gpui/**'
```

Keep this project skill, the fork notice above upstream's README and the
[GPUI workflow](../../../../.github/workflows/ci-gpui.yml). Keep upstream's
release jobs separate. Check whether upstream now covers either change in
`vrc-get-vpm` before keeping a local patch. One reads a user package manifest
without registering it. The other saves Unity editor paths as plain text
and reads older quoted paths.

## Test the merged code

GPUI uses its own Cargo workspace and lockfile. Check the [build requirements](../../../../alcom-gpui/packaging/README.md#build-requirements),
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

After the checks pass, review the staged merge. Commit it on `native/gpui`
only when a merge is pending.

```bash
git status --short --branch
git diff --cached --stat
test "$(git branch --show-current)" = native/gpui &&
test "$(git rev-parse --verify MERGE_HEAD)" = "$target" &&
git diff --exit-code &&
git commit -m "chore(gpui): merge upstream master at $(git rev-parse --short "$target")"
```

Return to [Integrate and verify](../SKILL.md#integrate-and-verify) to finish
the ports and check the result. Before reporting success, verify that
`git rev-parse master` prints the saved target and
`git merge-base --is-ancestor "$target" native/gpui` succeeds.

## Publish only when requested

Skip this section unless the user authorized a push. Verify the push URL
and review `git log --oneline origin/native/gpui..native/gpui` for any
unpublished work. Push only the requested branches. The first command
sends the exact upstream commit to the fork. The second publishes all local
GPUI commits. If someone else pushed first, fetch and review the new commits.

```bash
test "$(git rev-parse master)" = "$target" &&
git push origin refs/heads/master:refs/heads/master
```

```bash
gpui=$(git rev-parse native/gpui)
git merge-base --is-ancestor "$target" "$gpui" &&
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
cover Linux, Windows and macOS. The [CI notes](../../../../alcom-gpui/packaging/README.md#what-ci-checks)
explain how to inspect a screenshot failure. Fix failures on `native/gpui`
and check the new commit. The workflow discards the packages after testing.
