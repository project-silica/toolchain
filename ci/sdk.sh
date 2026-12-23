#!/usr/bin/env bash
# Assemble only the host bootstrap tools and their target libraries.
# A verified archive digest and attestation are required before unpacking
# a release. Inventory checks here detect installation or packaging errors.
set -euo pipefail
export LC_ALL=C
ci=$(cd "$(dirname "$0")" && pwd -P)
mode=${1:?create or check}
ws=$(realpath -e "${2:?workshop}")
root=$(realpath -m "${3:?bundle directory}")
sdk=$root/sdk
rust=$sdk/native-rust/current
llvm=$sdk/llvm-silica
archs=(amd64 aarch64)
revision=$(git -C "$ws" rev-parse HEAD)
case "$mode" in
  create)
    mkdir "$root"
    mkdir -p "$rust"
    cp -a --reflink=auto "$ws/target/llvm-silica" "$sdk/"
    cp -a --reflink=auto "$ws/target/native-rust/current/." "$rust/"
    for arch in "${archs[@]}"; do
      cp -a --reflink=auto "$ws/target/sysroot-$arch-projectsilica-silica" "$sdk/"
    done
    cp "$ws/bootstrap.pins" "$sdk/bootstrap.pins"
    echo "$revision" >"$sdk/WORKSHOP"
    {
      for repo in os idl kernel system .github toolchain llvm-project mlibc rust; do
        printf '%s ' "$repo"
        git -C "$ws/$repo" rev-parse HEAD
      done
    } >"$sdk/SOURCES"
    "$ci/inventory.sh" "$sdk" >"$root/INVENTORY"
    ;;
  check)
    "$ci/inventory.sh" "$sdk" | cmp - "$root/INVENTORY"
    cmp "$ws/bootstrap.pins" "$sdk/bootstrap.pins"
    echo "$revision" | cmp - "$sdk/WORKSHOP"
    for repo in os idl kernel system .github toolchain llvm-project mlibc rust; do
      printf '%s ' "$repo"
      git -C "$ws/$repo" rev-parse HEAD
    done | cmp - "$sdk/SOURCES"
    ;;
  *) echo "expected create or check" >&2; exit 2 ;;
esac

"$ci/needs.sh" "$sdk"
unset LD_LIBRARY_PATH LIBRARY_PATH CPATH CPLUS_INCLUDE_PATH RUSTFLAGS RUSTC_WRAPPER
(cd "$rust" && sha256sum --quiet -c SHA256SUMS && find . -type l -printf '%P\t%l\n' | sort | cmp - SYMLINKS)
for tool in rustc clippy-driver cargo-clippy; do "$rust/bin/$tool" --version; done
for arch in "${archs[@]}"; do
  triple=$arch-projectsilica-silica
  test "$(readlink -e "$llvm/sysroot/$triple")" = "$sdk/sysroot-$triple"
  echo '#include <iostream>' | "$llvm/bin/clang++" --target="$triple" -x c++ -fsyntax-only -
done
cd "$ws/toolchain"
cargo run --locked --offline -- "$llvm/bin/clang" "$ws/llvm-project" "$rust/bin/rustc" "$ws/rust" --link
