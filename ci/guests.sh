#!/usr/bin/env bash
set -euo pipefail
arch=${1:?architecture}
test "${GITHUB_ACTIONS:-}" = true
test "${RUNNER_ENVIRONMENT:-}" = github-hosted
ci=$(cd "$(dirname "$0")" && pwd -P)
"$ci/kvm.sh"
export SILICA_REQUIRE_KVM=1
./tools/init.sh
case "$arch" in
  amd64) guests=(--guest hosted --guest toolchain) ;;
  aarch64) guests=(--arch all --guest hosted_aarch64 --guest toolchain_aarch64) ;;
  *) echo "no guests for $arch" >&2; exit 2 ;;
esac
./tools/test.sh --fresh "${guests[@]}"
reports=(target/runs/test.*/results.tsv)
test "${#reports[@]}" -eq 1
awk -v arch="$arch" -f "$ci/guests.awk" "${reports[0]}"
