#!/usr/bin/env bash
# Stable, location-independent binary inventory. Include modes and
# directories, and never dereference a link while hashing the tree.
set -euo pipefail
export LC_ALL=C
cd -P -- "${1:?SDK root}"
find . -mindepth 1 -print0 | sort -z | while IFS= read -r -d '' entry; do
  if [[ -L $entry ]]; then
    destination=$(readlink -e -- "$entry") || { echo "unresolved link $entry" >&2; exit 1; }
    if [[ $(readlink -- "$entry") = /* || $destination != "$PWD/"* ]]; then
      echo "non-relocatable link $entry" >&2
      exit 1
    fi
  elif [[ ! -d $entry && ! -f $entry ]]; then
    echo "unsupported SDK entry $entry" >&2
    exit 1
  fi
done
find . -mindepth 1 -printf '%y %m %p\0%l\0' | {
  # Sort one record per path. Keep the raw target with the corresponding
  # link even if its name contains line breaks or separators.
  while IFS= read -r -d '' entry && IFS= read -r -d '' target; do
    printf '%q %q\0' "$entry" "$target"
  done
} | sort -z
find . -type f -print0 | sort -z | xargs -0 -r sha256sum --zero --
