#!/bin/sh
# GPUI promotion contract dry run. See
# scripts/check-gpui-promotion.py.
# Usage: scripts/check-gpui-promotion.sh
set -eu
cd "$(dirname "$0")/.."
exec python3 scripts/check-gpui-promotion.py "$@"
