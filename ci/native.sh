#!/usr/bin/env bash
set -euo pipefail
stage=${1:?build stage}
arch=${2:?architecture of the SDK}
ci=$(cd "$(dirname "$0")" && pwd -P)
base=$PWD
ws=$base/workshop
work=$ws/target/native-sdk-build/$arch
test "${GITHUB_REPOSITORY:?}" = project-silica/toolchain
test "${GITHUB_REF:?}" = refs/heads/main
[[ ${WORKSHOP_REVISION:?} =~ ^[0-9a-f]{40}$ ]] || { echo 'expected a full workshop commit' >&2; exit 1; }
case "$arch" in amd64|aarch64) ;; *) echo "no SDK for $arch" >&2; exit 2 ;; esac
git clone --quiet --single-branch --branch main --no-tags --no-checkout https://github.com/project-silica/workshop.git "$ws"
cd "$ws"
git merge-base --is-ancestor "$WORKSHOP_REVISION" refs/remotes/origin/main
git checkout --quiet --detach "$WORKSHOP_REVISION"
./bootstrap.sh --toolchain
./tools/pin.sh --group toolchain --check
pkgs=(cmake ninja-build zstd jq)
if [ "$stage" = guest ]; then
  pkgs+=(qemu-system qemu-system-gui ovmf qemu-efi-aarch64 mtools socat swtpm dosfstools exfatprogs e2fsprogs xorriso)
fi
sudo apt-get update -qq -o Acquire::Retries=3
sudo apt-get install -qq -y --no-install-recommends "${pkgs[@]}"
channel=$(sed -n 's/^channel *= *"\([^"]*\)".*/\1/p' system/rust-toolchain.toml)
rustup toolchain install "${channel:?missing channel}" --profile minimal --component rust-src,clippy,rustfmt,llvm-tools
nightly=$(sed -n 's/^nightly *= *"\([^"]*\)".*/\1/p' workspace.toml)
rustup toolchain install "${nightly:-$channel}" --profile minimal --component rust-src
rustup override set "$channel"
./tools/toolchain.sh --prebuilt
export SILICA_MEMORY_MAX=14G
df -h .
case "$stage" in
  llvm)
    ./tools/native-sdk.sh --arch "$arch" --stop-after llvm
    tar --zstd -C "$work" -cf "$base/llvm-$arch.tar.zst" llvm-prefix
    ;;
  sdk)
    mkdir -p "$work"
    tar --zstd -C "$work" -xf "$base/llvm-$arch.tar.zst"
    ./tools/native-sdk.sh --arch "$arch" --skip-llvm
    tar --sort=name --mtime=@0 --numeric-owner --group=0 --owner=0 --zstd \
      -C target/native-sdk/"$arch" -cf "$base/silica-sdk-$arch.tar.zst" .
    ;;
  guest)
    mkdir -p "target/native-sdk/$arch"
    tar --no-same-owner --same-permissions --zstd -C "target/native-sdk/$arch" -xf "$base/silica-sdk-$arch.tar.zst"
    "$ci/kvm.sh"
    export SILICA_REQUIRE_KVM=1 SILICA_SDK_SMP=4 SILICA_QEMU_TIMEOUT=5400
    ./tools/init.sh
    guest=native_sdk
    if [ "$arch" = aarch64 ]; then guest=native_sdk_aarch64 SILICA_QEMU_TIMEOUT=18000; fi
    ./tools/test.sh --fresh --arch all --guest "$guest"
    grep -Pq "^pass\tsystem\\.$arch\tnative_sdk\t" target/runs/test.*/results.tsv
    ;;
  *) echo "unknown stage $stage" >&2; exit 2 ;;
esac
df -h .
