#!/usr/bin/env bash
set -eu

cd "$(dirname "${BASH_SOURCE[0]}")/.."
branch="${GITHUB_REF_NAME:-main}"

# Every Cargo invocation resolves all members, including the kit and its host.
for sibling in flare-im-core-protocol flare-im-core-protocol-grpc flare-im-server-runtime flare-im-plugin-runtime "$@"; do
  url="https://github.com/flare-im/$sibling.git"
  git clone --depth 1 --branch "$branch" "$url" "../$sibling" 2>/dev/null \
    || git clone --depth 1 "$url" "../$sibling"
done
