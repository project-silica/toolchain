#!/usr/bin/env bash
set -euo pipefail
pkgs=(cmake ninja-build zstd jq)
case "${1:?what this machine is for}" in
  llvm) pkgs+=(clang-18 lld-18 zlib1g-dev libzstd-dev) ;;
  sdk) ;;
  guests) pkgs+=(qemu-system qemu-system-gui ovmf qemu-efi-aarch64 mtools socat swtpm dosfstools exfatprogs e2fsprogs xorriso) ;;
  *) echo "no machine is for $1" >&2; exit 2 ;;
esac
sudo apt-get update -qq -o Acquire::Retries=3
sudo apt-get install -qq -y --no-install-recommends "${pkgs[@]}"
channel=$(sed -n 's/^channel *= *"\([^"]*\)".*/\1/p' system/rust-toolchain.toml)
rustup toolchain install "${channel:?missing bootstrap channel}" --profile minimal --component rust-src,clippy,rustfmt,llvm-tools
nightly=$(sed -n 's/^nightly *= *"\([^"]*\)".*/\1/p' workspace.toml)
rustup toolchain install "${nightly:-$channel}" --profile minimal --component rust-src,miri
rustup override set "$channel"
rustc -vV
cargo -V
