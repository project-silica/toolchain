#!/usr/bin/env bash
# The signed object must describe every installed byte and link.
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

# A passing total cannot substitute for a missing test. Check both
# architectures, and reject a failure, a skip or duplicate results.
for suite in system.amd64 system.aarch64; do
  for test in hosted_{std_net,std,c,net,fault.{declined,inherited,breakpoint}} \
      toolchain_{macros,search_paths,cmake,build,elf,cxx_dyn,c_static_pie,zero_cap,idlc,process,pkgmake,sdk}; do
    printf 'pass\t%s\t%s\t\n' "$suite" "$test"
  done
done >"$tmp/results"
verify() { awk -f "$ci/guests.awk" "$1"; }
verify "$tmp/results"
for edit in '1s/pass/fail/' '2s/pass/skipped/' '3p' '/amd64/s/toolchain_process/other/' '/aarch64/d' '1s/system/other/'; do
  sed "$edit" "$tmp/results" >"$tmp/invalid"
  if verify "$tmp/invalid" 2>"$tmp/error"; then
    echo "accepted invalid results ($edit)" >&2
    exit 1
  fi
done
echo 'SDK guest report tests passed'
