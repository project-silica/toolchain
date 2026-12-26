#!/usr/bin/env bash
set -euo pipefail
ws=${1:?workspace} revision=${2:?commit it must be at}
refuse() { echo "ERROR: workspace: $*" >&2; exit 1; }
[[ $revision =~ ^[0-9a-f]{40}$ ]] || refuse "$revision is not a full commit"
cd "$ws"
head=$(git rev-parse HEAD)
[ "$head" = "$revision" ] || refuse "it is at $head, not at $revision"
git merge-base --is-ancestor "$revision" refs/remotes/origin/main || refuse "$revision is not on main"
./bootstrap.sh --toolchain
./tools/pin.sh --group core --group toolchain --check
