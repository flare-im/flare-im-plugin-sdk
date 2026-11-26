#!/usr/bin/env bash
# Naming gate: no tracked file names the former product. Only this file, which has to spell the
# word to look for it, passes.
set -euo pipefail
cd "$(dirname "$0")/.."

word='soc''ial'
self='scripts/check-naming.sh'

hits=$(git grep -I -n -i "$word" -- . ":(exclude)$self" || true)
left=$hits
# File names count as well.
names=$(git ls-files | grep -i "$word" || true)

if [[ -n "$left" || -n "$names" ]]; then
  echo "naming gate: the former product name is still in tracked files:" >&2
  [[ -n "$left" ]] && printf '%s\n' "$left" >&2
  [[ -n "$names" ]] && printf 'file name: %s\n' $names >&2
  exit 1
fi
echo "naming gate: clean"
