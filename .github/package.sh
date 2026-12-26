#!/usr/bin/env bash
# The files of the Windows download, put in the folder $1 from what was built in $2.
set -euo pipefail
cd "$(dirname "$0")/.."
out=$1 built=$2
mkdir -p "$out"
cp "$built/examples/valley.exe" "$built/wayfire.exe" "$out/"
cp -r examples/valley/assets examples/valley/textures "$out/"
cp LICENSE NOTICE src/font/OFL.txt "$out/"
cp .github/release-readme.txt "$out/README.txt"
