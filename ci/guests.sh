#!/usr/bin/env bash
# Require real installed tools and a complete guest report for one ABI.
#   guests.sh amd64|aarch64
set -euo pipefail
arch=${1:?architecture}
test "${GITHUB_ACTIONS:-}" = true
test "${RUNNER_ENVIRONMENT:-}" = github-hosted
uid=$(id -u)
test "$uid" != 0
test -c /dev/kvm
# Host provisioning follows the workshop's KVM rule. Reopening the
# device under udev must retain access for the runner and the KVM group.
sudo mkdir -p /run/udev/rules.d
rule=/run/udev/rules.d/99-silica-kvm.rules
printf 'SUBSYSTEM=="misc", KERNEL=="kvm", OWNER:="%s", MODE:="0660"\n' "$uid" | sudo tee "$rule"
sudo udevadm verify "$rule"
sudo udevadm control --reload
sudo udevadm trigger --action=change --settle /dev/kvm
test "$(stat -c %u /dev/kvm)" = "$uid"
test -r /dev/kvm
test -w /dev/kvm
export SILICA_REQUIRE_KVM=1
./tools/init.sh
ci=$(cd "$(dirname "$0")" && pwd -P)
case "$arch" in
  amd64) guests=(--guest hosted --guest toolchain) ;;
  # Arm's alone have names of their own: `--arch all` is both.
  aarch64) guests=(--arch all --guest hosted_aarch64 --guest toolchain_aarch64) ;;
  *) echo "no guests for $arch" >&2; exit 2 ;;
esac
./tools/test.sh --fresh "${guests[@]}"
reports=(target/runs/test.*/results.tsv)
test "${#reports[@]}" -eq 1
awk -v arch="$arch" -f "$ci/guests.awk" "${reports[0]}"
