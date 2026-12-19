#!/bin/sh
# Guard shared by the four build jobs in
# .github/workflows/build.yml: refuse a checkout whose GPUI
# crate builds a differently named binary, up front, instead of
# failing obscurely on a missing target/release/whatnext during
# packaging. A dispatch checks out a tag's tree while the
# workflow file comes from the default branch, so the tree under
# test is not guaranteed to be this project's tree.
set -eu
cd "$(dirname "$0")/../.."

bin_name="$(awk '/^\[\[bin\]\]/{in_bin=1; next} /^\[/{in_bin=0} in_bin && /^name = /{gsub(/"/, "", $3); print $3; exit}' crates/gpui/Cargo.toml)"
if [ -z "$bin_name" ]; then
    bin_name="$(grep -m1 '^name = ' crates/gpui/Cargo.toml | sed 's/.*\"\(.*\)\".*/\1/')"
fi
if [ "$bin_name" != "whatnext" ]; then
    echo "refusing to build this checkout: its GPUI crate builds a binary named '$bin_name', but this workflow packages 'whatnext'." >&2
    echo "This workflow only packages the whatnext binary." >&2
    exit 1
fi
echo "checkout builds the whatnext binary"
