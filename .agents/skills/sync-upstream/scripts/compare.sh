#!/usr/bin/env bash
# Inspect local Git objects only. Run after fetching, before merging into GPUI.
set -euo pipefail
export GIT_PAGER=cat

commit() {
    git rev-parse --verify --end-of-options "$1^{commit}"
}

if [[ $(git rev-parse --is-shallow-repository) == true ]]; then
    echo "Fetch the full history before comparing upstream changes." >&2
    exit 1
fi

case $# in
    0)
        native=$(commit refs/heads/native/gpui)
        target=$(commit refs/remotes/upstream/master)
        if ! from=$(git merge-base --all "$native" "$target") || [[ $from == *$'\n'* ]]; then
            echo "Cannot identify a unique upstream base. Inspect the histories first." >&2
            exit 1
        fi
        printf 'native=%s\n' "$native"
        ;;
    2)
        from=$(commit "$1")
        target=$(commit "$2")
        if ! git merge-base --is-ancestor "$from" "$target"; then
            echo "Expected an older upstream commit and its descendant." >&2
            exit 1
        fi
        ;;
    *)
        echo "Usage: bash $0 [OLD_UPSTREAM NEW_UPSTREAM]" >&2
        exit 2
        ;;
esac

printf 'from=%s\ntarget=%s\n' "$from" "$target"
if [[ $from == "$target" ]]; then
    echo "No incoming commits. To audit an earlier change, pass both upstream revisions."
    exit 0
fi

printf '\nUpstream commits\n'
git log --reverse --topo-order --oneline "$from..$target" --
printf '\nChanged paths across the whole repository\n'
git diff --no-ext-diff --no-textconv --find-renames --name-status "$from" "$target" --
