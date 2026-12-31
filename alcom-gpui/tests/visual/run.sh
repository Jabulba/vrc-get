#!/usr/bin/env bash
# Compare the Linux GPUI workspace. Pass one case name to check just that screen.
# Open target/visual/index.html to review the result. After approving a change,
# copy just that case from target/visual/current/ to tests/visual/approved/.
set -euo pipefail
if [[ ${1-} == --help ]]; then
    cat <<'HELP'
Run tests/visual/run.sh [case] from alcom-gpui on Linux.
For example, tests/visual/run.sh library-list checks the compact project list.

Use the GPUI build dependencies, Mesa Lavapipe and the fonts in fonts.sha256.
Set ALCOM_FONT_DIR if you keep those fonts outside /usr/share/fonts.

Open target/visual/index.html to compare images. To accept an intentional
change, copy the reviewed PNG from target/visual/current/ to tests/visual/approved/.
Run the tests again. A normal run never updates the approved files.
HELP
    exit 0
fi
cd "$(dirname "$0")/../.."
if [[ $(uname -s) != Linux || $# -gt 1 ]]; then
    echo "Run tests/visual/run.sh [case] on Linux." >&2
    exit 2
fi

# The reference machine uses Mesa Lavapipe 26.3.3, Noto Sans and Noto Sans Mono
# (20260601), Noto Sans Symbols 2 and Noto Sans CJK (2.004).
driver=/usr/share/vulkan/icd.d/lvp_icd.$(uname -m).json
[[ -f $driver ]] || driver=/usr/share/vulkan/icd.d/lvp_icd.json
if [[ ! -f $driver ]]; then
    echo "Install the Mesa Lavapipe Vulkan driver." >&2
    exit 2
fi
export VK_DRIVER_FILES="$driver" TZ=UTC SEED=0
export ALCOM_VISUAL_CASE="${1-}"
export ALCOM_VISUAL_FONTS=
while read -r digest name; do
    font=$(find -L "${ALCOM_FONT_DIR:-/usr/share/fonts}" -type f -name "$name" -print -quit)
    if [[ -z $font || $(sha256sum "$font" | cut -d' ' -f1) != "$digest" ]]; then
        echo "Missing or different $name. Set ALCOM_FONT_DIR to the fonts listed in tests/visual/fonts.sha256." >&2
        exit 2
    fi
    ALCOM_VISUAL_FONTS+="$font"$'\n'
done < tests/visual/fonts.sha256

rm -f target/visual/index.html target/visual/{current,approved,diff}/*.png
# CI builds on Ubuntu and renders in the reference container without a Rust toolchain.
if [[ -n ${ALCOM_VISUAL_TEST_BINARY:-} ]]; then
    runner=("$ALCOM_VISUAL_TEST_BINARY")
else
    runner=(cargo test --locked -p alcom-gpui --lib --)
fi
"${runner[@]}" --ignored --nocapture --exact projects_view::library::visual::approved_workspace
test -s target/visual/index.html
