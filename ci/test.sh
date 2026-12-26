#!/usr/bin/env bash
set -euo pipefail
ci=$(cd "$(dirname "$0")" && pwd -P)
tmp=$(mktemp -d)
trap 'rm -rf "${tmp:?}"' EXIT
sdk=$tmp/sdk
mkdir -p "$sdk/dir"
printf 'compiler\n' >"$sdk/dir/tool"
ln -s dir/tool "$sdk/link"
"$ci/inventory.sh" "$sdk" >"$tmp/expected"
cp -a "$sdk" "$tmp/moved"
"$ci/inventory.sh" "$tmp/moved" >"$tmp/actual"
cmp "$tmp/expected" "$tmp/actual"
changed() {
  if "$ci/inventory.sh" "$sdk" >"$tmp/changed" && cmp -s "$tmp/expected" "$tmp/changed"; then
    echo "accepted modified tree ($1)" >&2
    exit 1
  fi
}
chmod +x "$sdk/dir/tool"
changed mode
chmod -x "$sdk/dir/tool"
echo changed >"$sdk/dir/tool"
changed bytes
echo compiler >"$sdk/dir/tool"
touch "$sdk/extra"
changed extra
unlink "$sdk/extra"
unlink "$sdk/link"
changed missing
ln -s ./dir/tool "$sdk/link"
changed destination
reject() {
  if "$ci/inventory.sh" "$sdk" >"$tmp/rejected"; then
    echo "accepted unsafe entry ($1)" >&2
    exit 1
  fi
}
for path in "$sdk/dir/tool" ../actual ../missing link; do
  ln -sfn "$path" "$sdk/link"
  reject "$path"
done
unlink "$sdk/link"
mkfifo "$sdk/fifo"
reject fifo
echo 'SDK inventory tests passed'

verify() { awk -v arch="$1" -f "$ci/guests.awk" "$2"; }
for arch in amd64 aarch64; do
  for test in hosted_{std_net,std,c,net,growth,fault.{declined,inherited,breakpoint}} \
      toolchain_{macros,search_paths,cmake,build,elf,cxx_dyn,c_static_pie,zero_cap,idlc,process,pkgmake,sdk}; do
    printf 'pass\tsystem.%s\t%s\t\n' "$arch" "$test"
  done >"$tmp/results.$arch"
done
for arch in amd64 aarch64; do
  verify "$arch" "$tmp/results.$arch"
  for edit in '1s/pass/fail/' '2s/pass/skipped/' '3p' 's/toolchain_process/other/' '4d' '1s/system/other/' d; do
    sed "$edit" "$tmp/results.$arch" >"$tmp/invalid"
    if verify "$arch" "$tmp/invalid" 2>"$tmp/error"; then
      echo "accepted invalid results ($arch, $edit)" >&2
      exit 1
    fi
  done
done
for wrong in "amd64 aarch64" "aarch64 amd64" "all amd64" "'' amd64"; do
  read -r arch other <<<"$wrong"
  if verify "$arch" "$tmp/results.$other" 2>"$tmp/error"; then
    echo "accepted $other results as $arch" >&2
    exit 1
  fi
done
echo 'SDK guest report tests passed'

mkdir -p "$tmp/host/llvm-silica/bin" "$tmp/host/native-rust/current/lib"
cc=${CC:-cc}
lib() { echo 'int f(void) { return 0; }' | "$cc" -shared -fPIC -Wl,-soname,"$2" -x c - -o "$1"; }
prog() { echo 'int f(void); int main(void) { return f(); }' | "$cc" -x c - -x none "$1" -o "$tmp/host/llvm-silica/bin/tool"; }
echo '#!/bin/sh' >"$tmp/host/llvm-silica/bin/script"
if "$ci/needs.sh" "$tmp/host" 2>"$tmp/error"; then echo 'accepted an SDK with no program' >&2; exit 1; fi
lib "$tmp/host/native-rust/current/lib/libours.so.1" libours.so.1
prog "$tmp/host/native-rust/current/lib/libours.so.1"
"$ci/needs.sh" "$tmp/host"
lib "$tmp/libtheirs.so.2" libtheirs.so.2
prog "$tmp/libtheirs.so.2"
if "$ci/needs.sh" "$tmp/host" 2>"$tmp/error"; then echo 'accepted a library of the build machine' >&2; exit 1; fi
grep -q 'llvm-silica/bin/tool needs libtheirs.so.2' "$tmp/error"
echo 'SDK library tests passed'

workshop=$tmp/workshop
git init -q -b main "$workshop"
mkdir "$workshop/tools"
for tool in bootstrap tools/pin; do
  printf '#!/bin/sh\necho "%s $*" >>"%s"\n' "$tool" "$tmp/called" >"$workshop/$tool.sh"
  chmod +x "$workshop/$tool.sh"
done
commit() {
  git -C "$workshop" -c user.name=t -c user.email=t@localhost -c commit.gpgsign=false commit -q --allow-empty -m "$1"
  git -C "$workshop" rev-parse HEAD
}
landed=$(commit landed)
git -C "$workshop" update-ref refs/remotes/origin/main "$landed"
"$ci/workspace.sh" "$workshop" "$landed"
aside=$(commit aside)
refused() {
  if "$ci/workspace.sh" "$workshop" "$1" 2>"$tmp/error" || ! grep -q "$2" "$tmp/error"; then
    echo "not refused because it $2: $1: $(cat "$tmp/error")" >&2
    exit 1
  fi
}
refused "$aside" 'is not on main'
refused "$landed" 'is at'
refused main 'is not a full commit'
refused "${landed:0:39}" 'is not a full commit'
cmp "$tmp/called" - <<<$'bootstrap --toolchain\ntools/pin --group core --group toolchain --check'
echo 'workspace tests passed'
