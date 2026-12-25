#!/usr/bin/env bash
set -euo pipefail
cd -P -- "${1:?SDK root}"
declare -A known
for lib in ld-linux-x86-64.so.2 lib{c,m}.so.6 libgcc_s.so.1 libstdc++.so.6 lib{z,zstd}.so.1; do known[$lib]=1; done
while IFS= read -r -d '' lib; do known[${lib##*/}]=1; done < <(find llvm-silica native-rust -name '*.so*' -print0)
seen=0 bad=0
while IFS= read -r -d '' file; do
  [ "$(head -c 4 -- "$file" | od -An -tx1)" = ' 7f 45 4c 46' ] || continue
  needs=$(readelf -dW -- "$file" | sed -n 's/.*(NEEDED).*\[\(.*\)\]$/\1/p')
  [ -n "$needs" ] || continue
  seen=1
  while IFS= read -r lib; do
    [ -z "${known[$lib]:-}" ] || continue
    echo "$file needs $lib, which is neither in the SDK nor on every machine" >&2
    bad=1
  done <<<"$needs"
done < <(find llvm-silica native-rust -path '*-projectsilica-silica' -prune -o -type f -print0)
[ "$seen" = 1 ] || { echo 'no host program found' >&2; exit 1; }
exit "$bad"
