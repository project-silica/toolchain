#!/usr/bin/env bash
set -euo pipefail
stage=${1:?build stage}
ci=$(cd "$(dirname "$0")" && pwd -P)
base=$PWD
ws=$(cd "${2:?workspace to build in}" && pwd -P)
arch=${3:?architecture of the SDK}
work=$ws/target/native-sdk-build/$arch
test "${GITHUB_REPOSITORY:?}" = project-silica/toolchain
test "${GITHUB_REF:?}" = refs/heads/main
case "$arch" in amd64|aarch64) ;; *) echo "no SDK for $arch" >&2; exit 2 ;; esac
cd "$ws"
if [ "$stage" = guest ]; then "$ci/host.sh" guests; else "$ci/host.sh" sdk; fi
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
