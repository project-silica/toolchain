#!/usr/bin/env bash
# The libraries the SDK's host programs may take from the machine they run
# on: those whose version every Linux distribution of these years agrees on.
# Anything else is in the SDK, or the SDK runs only where it was built.
set -euo pipefail
cd -P -- "${1:?SDK root}"
declare -A known
for lib in ld-linux-x86-64.so.2 lib{c,m}.so.6 libgcc_s.so.1 libstdc++.so.6 lib{z,zstd}.so.1; do known[$lib]=1; done
while IFS= read -r -d '' lib; do known[${lib##*/}]=1; done < <(find llvm-silica native-rust -name '*.so*' -print0)
seen=0 bad=0
while IFS= read -r -d '' file; do
  [ "$(head -c 4 -- "$file" | od -An -tx1)" = ' 7f 45 4c 46' ] || continue
  # An object or an archive member has no dynamic section, and needs nothing.
  needs=$(readelf -dW -- "$file" | sed -n 's/.*(NEEDED).*\[\(.*\)\]$/\1/p')
  [ -n "$needs" ] || continue
  seen=1
  while IFS= read -r lib; do
    [ -z "${known[$lib]:-}" ] || continue
    echo "$file needs $lib, which is neither in the SDK nor on every machine" >&2
    bad=1
  done <<<"$needs"
# The target libraries beside the compiler are Silica's, not the host's.
done < <(find llvm-silica native-rust -path '*-projectsilica-silica' -prune -o -type f -print0)
[ "$seen" = 1 ] || { echo 'no host program found' >&2; exit 1; }
exit "$bad"
