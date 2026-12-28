#!/usr/bin/env bash
# The files of a download (Windows or Linux), put in the folder $1 from what was built in $2.
set -euo pipefail
cd "$(dirname "$0")/.."
out=$1 built=$2
mkdir -p "$out"
x=; [ -f "$built/wayfire.exe" ] && x=.exe
cp "$built/examples/valley$x" "$built/wayfire$x" "$out/"
cp -r examples/valley/assets examples/valley/textures "$out/"
cp LICENSE NOTICE src/font/OFL.txt "$out/"
cp .github/release-readme.txt "$out/README.txt"
# the licences of what is built into the two exes: the crates, and Rust's own library
python .github/notices.py "$out/THIRD-PARTY.txt" "$(rustc -vV | sed -n 's/^host: //p')"
cp "$(rustc --print sysroot)/share/doc/rust/COPYRIGHT-library.html" "$out/THIRD-PARTY-rust-std.html"
