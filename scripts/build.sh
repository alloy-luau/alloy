#!/usr/bin/env bash
# Builds every crate in the workspace and, when the extensions repo is
# checked out beside this one, the VS Code extension.
#
#   scripts/build.sh [--release] [--no-package]
#
# The crates build in debug mode; --release builds them with the release
# profile. The extension installs its dependencies when node_modules is
# missing or older than package-lock.json, compiles the TypeScript, and
# packages a .vsix. --no-package stops after the compile step.
#
# The extension does not bundle the server. It starts `alloy lsp` from
# PATH or from the `alloy-luau.server.path` setting.
set -euo pipefail

root="$(cd "$(dirname "$0")/.." && pwd)"
ext="$root/../extensions/vscode"
profile=debug
package=1
for a in "$@"; do
  case "$a" in
    --release) profile=release ;;
    --no-package) package=0 ;;
    *)
      echo "usage: scripts/build.sh [--release] [--no-package]" >&2
      exit 1
      ;;
  esac
done

for tool in cargo npm; do
  if ! command -v "$tool" >/dev/null; then
    echo "$tool is not installed" >&2
    exit 2
  fi
done

echo "==> crates ($profile)"
cargo_args=(build --workspace --all-targets)
[ "$profile" = release ] && cargo_args+=(--release)
(cd "$root" && cargo "${cargo_args[@]}")

if [ ! -d "$ext" ]; then
  echo "no extensions checkout beside this repo; skipping the extension"
  echo
  echo "binary: $root/target/$profile/alloy"
  exit 0
fi

echo "==> extension: dependencies"
if [ ! -d "$ext/node_modules" ] || [ "$ext/package-lock.json" -nt "$ext/node_modules" ]; then
  (cd "$ext" && npm ci)
else
  echo "node_modules is current"
fi

echo "==> extension: compile"
(cd "$ext" && npm run compile)

if [ "$package" = 1 ]; then
  echo "==> extension: package"
  (cd "$ext" && npm run package)
fi

echo
echo "binary: $root/target/$profile/alloy"
if [ "$package" = 1 ]; then
  vsix="$(ls -t "$ext"/*.vsix | head -1)"
  echo "extension: $vsix"
fi
