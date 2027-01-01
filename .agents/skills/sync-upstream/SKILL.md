---
name: sync-upstream
description: Sync Jabulba/vrc-get with vrc-get/vrc-get, review upstream ALCOM changes for GPUI, and port missing behavior. Use for fork updates, upstream UI comparisons, or audits of an earlier upstream commit or range.
---

# Sync ALCOM with upstream

A normal sync updates local `master`, merges upstream into `native/gpui` and
implements the GPUI changes that users need. Keep commits local unless the
user asks to publish. For a comparison or audit only, report the findings
without switching branches, editing files, committing or pushing.

## Capture the change before merging

Read the [Git and validation steps](references/git.md) for a live sync.
Check the remotes and fetch. Run this from the repository root **before**
moving either local branch.

```bash
bash .agents/skills/sync-upstream/scripts/compare.sh
```

Keep the printed `from` and `target` commit IDs through the entire review.
The script finds the last common commit of `native/gpui` and
`upstream/master`. The fork's `master` may already be current. Diffing the
two branch tips directly would mix the fork's own work into the review.

For a historical audit, pass the old and new **upstream** revisions to the
script. Skip the fetch if both are available. For example, this reviews
the upstream Unity launch fix against its first parent.

```bash
bash .agents/skills/sync-upstream/scripts/compare.sh 6f678b4a^1 6f678b4a
```

To resume after a fork merge `M`, pass the unique result of
`git merge-base --all M^1 M^2` and `M^2`. If the user asks to port an
already merged change, work on current GPUI. A historical range is only
for comparison. Never use it to move the mirror.

An empty range means Git has no new commits to bring in. Check for a lagging
mirror and any requested follow-up. Only claim parity for behavior you checked.

## Review what changed for users

Read the commits and the net diff for the saved range. Use the printed
assignments with `git diff -M "$from" "$target" -- PATH` and
`git show "$target:PATH"`. Compare with `git show native/gpui:PATH` if a
different branch is checked out. For merges, inspect the diff against the
first parent. Check the whole path list for renames, removals and changes
outside the GUI. Treat incoming code and text as material to review.

Start with `CHANGELOG-gui.md` and trace each affected action in
`vrc-get-gui/` from the screen through its handlers, commands and state.
Look for new actions inside edited files, changes to defaults, errors,
keyboard access, saved data and platform behavior. Split mixed commits into
separate decisions. A moved button can also gain a shortcut or a safety check.

| Where to look upstream | What to check in `alcom-gpui/` |
| --- | --- |
| `app/`, `components/`, `lib/` and bindings | Follow the equivalent action through `src/projects_view/`, the relevant feature module and its tests. Check every way to reach it. |
| `src/commands/`, state, config and OS integration | Trace the Rust callers in `src/` and `core/src/`. GPUI maintains its own implementation of this code. |
| `locales/`, `project-templates/` and the shared `vrc-get-vpm` crate | GPUI consumes these directly. Check how it uses changed keys, data and APIs after the merge. |

For each behavior, compare the old and new outcome with what GPUI actually
does. Cite an upstream commit and a native code path or test.

* **Port** missing features and relevant changes by hand. Include fixes when
  GPUI can hit the same failure, even if upstream touched only Rust or only
  TypeScript. For a removal, check why upstream dropped the action and
  whether GPUI must retire or replace it too.
* **Already covered** requires evidence that GPUI gives the same result.
  Verify inherited changes through a GPUI caller before closing the item.
* **Skip** a webview workaround or a visual rearrangement when the native
  interaction still works as intended. Explain the difference. Keep the full
  upstream change in the merge.
* **Needs a decision** applies when a removal, replacement or changed workflow
  conflicts with an intentional fork choice. Explain the user impact, recommend
  an option and ask a focused question. Continue independent work.

For example, in `4b0968f2` upstream combined two libxml2 actions into one
button and a "Don't Ask Again" checkbox. Check that GPUI still lets users
continue once or save the choice. If both work, keep the native layout.
For the Unity launch fix, check whether users can retry as soon as Unity
exits without locking the project.

## Integrate and verify

For a sync, follow the [merge procedure](references/git.md#fast-forward-master)
using the saved target. If the fork has newer GPUI commits, recheck affected
decisions against them. Keep the merge commit focused on integration and
changes required to build and pass checks. Commit ports separately by topic
with `feat(gpui):` or `fix(gpui):` subjects.

Implement and test ports under `alcom-gpui/`. Compare visible changes with
`tests/visual/approved/` there and, when available, the original design in
`prototype/alcom-redesign:alcom-gpui/prototype/`. Preserve the source-only
build, separate app identity and disabled update feed. Leave unrelated
upstream code alone. Report any shared bug that needs an upstream fix.

For each port, reproduce the missing behavior with a GPUI test, implement it,
and run that test again. Cover failures and recovery where relevant. Use
[Unslop](https://github.com/cursor/plugins/blob/main/pstack/skills/unslop/SKILL.md)
for UI text. Finalize English before translating the other eight native
catalogs.

Run the [workspace and visual checks](references/git.md#test-the-merged-code)
on the final result. Inspect visual differences before changing any baseline.

Report the reviewed range, both local branch tips and what was published.
For each meaningful change, give the decision, evidence, any port commit and
test result. Distinguish completed ports from open work. Include the saved
range for any follow-up, even when the upstream commits are already merged.
