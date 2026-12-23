#!/usr/bin/env bash
# One stage per clean hosted runner, with no release or OIDC permissions.
set -euo pipefail
stage=${1:?build stage}
ci=$(cd "$(dirname "$0")" && pwd -P)
base=$PWD
ws=$base/workshop
test "${GITHUB_REPOSITORY:?}" = project-silica/toolchain
test "${GITHUB_REF:?}" = refs/heads/main
test "$(git rev-parse HEAD)" = "${GITHUB_SHA:?}"
[[ ${WORKSHOP_REVISION:?} =~ ^[0-9a-f]{40}$ ]] || { echo 'expected a full workshop commit' >&2; exit 1; }
git clone --quiet --single-branch --branch main --no-tags --no-checkout https://github.com/project-silica/workshop.git "$ws"
cd "$ws"
git merge-base --is-ancestor "$WORKSHOP_REVISION" refs/remotes/origin/main
git checkout --quiet --detach "$WORKSHOP_REVISION"
./bootstrap.sh --toolchain
test "$(git -C toolchain rev-parse HEAD)" = "$GITHUB_SHA"
./tools/pin.sh --toolchain --check
df -h .
pkgs=(cmake ninja-build zstd jq)
if [ "$stage" = guests ]; then
  arch=${2:?architecture of the guests}
  pkgs+=(qemu-system qemu-system-gui ovmf qemu-efi-aarch64 mtools socat swtpm dosfstools exfatprogs e2fsprogs xorriso)
else
  pkgs+=(clang-18 lld-18 zlib1g-dev libzstd-dev)
fi
sudo apt-get update -qq -o Acquire::Retries=3
sudo apt-get install -qq -y --no-install-recommends "${pkgs[@]}"
# Keep the initial compiler and Cargo explicit, including in workspaces
# without a rust-toolchain.toml. Rust's own stage zero comes from src/stage0.
channel=$(sed -n 's/^channel *= *"\([^"]*\)".*/\1/p' system/rust-toolchain.toml)
rustup toolchain install "${channel:?missing bootstrap channel}" --profile minimal --component rust-src,clippy,rustfmt,llvm-tools
# Miri exists in nightly Rust only: the one os names, or the workspace's own
# where that is a nightly.
nightly=$(sed -n 's/^nightly *= *"\([^"]*\)".*/\1/p' os/manifest.toml)
rustup toolchain install "${nightly:-$channel}" --profile minimal --component rust-src,miri
rustup override set "$channel"
rustc -vV
cargo -V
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
    # Ninja's graph includes headers and generated files. Transfer their
    # sub-second mtimes together, without the checkout's repository data.
    tar --format=pax --zstd --exclude=llvm-project/.git \
      -cf "$base/core.tar.zst" target/llvm-build llvm-project
    ;;
  frontend)
    tar --zstd -xf "$base/core.tar.zst"
    ./tools/pin.sh --toolchain --check
    host_llvm llvm
    tar --zstd -cf "$base/frontend.tar.zst" target/llvm-silica
    ;;
  sdk)
    tar --zstd -xf "$base/frontend.tar.zst"
    ./tools/toolchain.sh --skip-llvm --arch all
    ./tools/pin.sh --toolchain --check
    # The installed compiler must stand alone. Reclaim its build tree before packing.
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
./tools/pin.sh --toolchain --check
df -h .
