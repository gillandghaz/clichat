#!/bin/sh
# SPDX-License-Identifier: GPL-3.0-or-later
# Copyright (C) 2026 gillandghaz and Clichat contributors
#
# Builds the Linux setup program: dist/clichat-setup-<version>-linux-x86_64
#
#   1. Clichat itself (release)
#   2. setup without a payload  -> the small uninstaller
#   3. setup carrying both      -> the file people download
#
# Run from anywhere: sh native/scripts/package.sh
set -eu

root=$(cd "$(dirname "$0")/.." && pwd)
cd "$root"
command -v cargo >/dev/null 2>&1 || PATH="$HOME/.cargo/bin:$PATH"

version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -n 1)
work="$root/target/package"
mkdir -p "$work" dist

echo "1/3 Building Clichat $version"
cargo build --release -p clichat
cp target/release/clichat "$work/clichat"

echo "2/3 Building the uninstaller"
env -u CLICHAT_PAYLOAD -u CLICHAT_UNINSTALLER cargo build --release -p clichat-setup
cp target/release/clichat-setup "$work/uninstall"

echo "3/3 Building the setup program"
CLICHAT_PAYLOAD="$work/clichat" CLICHAT_UNINSTALLER="$work/uninstall" cargo build --release -p clichat-setup
out="dist/clichat-setup-$version-linux-x86_64"
cp target/release/clichat-setup "$out"
chmod +x "$out"

echo "Done: $root/$out ($(du -h "$out" | cut -f1))"
