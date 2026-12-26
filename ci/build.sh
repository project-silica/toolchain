#!/usr/bin/env bash
set -euo pipefail
stage=${1:?build stage}
ci=$(cd "$(dirname "$0")" && pwd -P)
base=$PWD
ws=$(cd "${2:?workspace to build in}" && pwd -P)
test "${GITHUB_REPOSITORY:?}" = project-silica/toolchain
test "${GITHUB_REF:?}" = refs/heads/main
test "$(git rev-parse HEAD)" = "${GITHUB_SHA:?}"
cd "$ws"
test "$(git -C toolchain rev-parse HEAD)" = "$GITHUB_SHA"
df -h .
if [ "$stage" = guests ]; then
  arch=${3:?architecture of the guests}
  "$ci/host.sh" guests
else
  "$ci/host.sh" llvm
fi
export SILICA_MEMORY_MAX=12G
host_llvm() {
  clang-18 --version
  ld.lld-18 --version
  cmake --version
  ninja --version
  CC=clang-18 CXX=clang++-18 LDFLAGS=-fuse-ld=lld-18 ./tools/toolchain.sh --stop-after "$1"
}
case "$stage" in
  core)
    host_llvm llvm-core
    tar --format=pax --zstd --exclude=llvm-project/.git \
      -cf "$base/core.tar.zst" target/llvm-build llvm-project
    ;;
  frontend)
    tar --zstd -xf "$base/core.tar.zst"
    ./tools/pin.sh --group core --group toolchain --check
    host_llvm llvm
    tar --zstd -cf "$base/frontend.tar.zst" target/llvm-silica
    ;;
  sdk)
    tar --zstd -xf "$base/frontend.tar.zst"
    ./tools/toolchain.sh --skip-llvm --arch all
    ./tools/pin.sh --group core --group toolchain --check
    test "$ws" = "${GITHUB_WORKSPACE:?}/workshop"
    rm -rf "$ws/target/rust-build"
    "$ci/sdk.sh" create "$ws" "$base/bundle"
    tar --sort=name --mtime=@0 --numeric-owner --group=0 --owner=0 --zstd \
      -C "$base/bundle" -cf "$base/silica-bootstrap.tar.zst" INVENTORY sdk
    ;;
  guests)
    mkdir "$base/relocated"
    tar --no-same-owner --same-permissions --zstd -C "$base/relocated" -xf "$base/silica-bootstrap.tar.zst"
    "$ci/sdk.sh" check "$ws" "$base/relocated"
    mv "$base/relocated/sdk"/{llvm-silica,native-rust,sysroot-*-projectsilica-silica} target/
    rustup toolchain link silica-native "$ws/target/native-rust/current"
    "$ci/guests.sh" "$arch"
    ;;
  *) echo "unknown stage $stage" >&2; exit 2 ;;
esac
./tools/pin.sh --group core --group toolchain --check
df -h .
