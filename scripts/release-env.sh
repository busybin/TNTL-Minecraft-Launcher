#!/bin/sh
# Source this before building release bundles:
#
#   . scripts/release-env.sh && cd apps/desktop && pnpm tauri build
#
# Without the remap flags the binaries embed the build machine's home directory
# (panic locations and dependency paths), which then ships in every release. The
# registry source directories are remapped first and one by one: a machine-local
# registry mirror would otherwise show up in every shipped binary.
set -eu

: "${HOME:?HOME is not set}"

flags=""
for dir in "$HOME"/.cargo/registry/src/*/; do
    [ -d "$dir" ] || continue
    flags="$flags --remap-path-prefix=${dir%/}=/cargo/registry/src"
done
flags="$flags --remap-path-prefix=$HOME=/build --remap-path-prefix=$HOME/.cargo=/cargo"

RUSTFLAGS="$flags ${RUSTFLAGS:-}"
export RUSTFLAGS
echo "RUSTFLAGS=$RUSTFLAGS"
