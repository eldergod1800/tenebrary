#!/usr/bin/env bash
# Builds the website (GitHub Pages), with the demo in demo/.
#   nix develop .#web -c site/build.sh [folder, default target/site]
# Try it: python3 -m http.server -d target/site 8000
set -euo pipefail
cd "$(dirname "$0")/.."
out=${1:-target/site}
rm -rf "$out"
mkdir -p "$out"
# No folder names of this computer in the public file.
export RUSTFLAGS="${RUSTFLAGS:-} --remap-path-prefix=$PWD=/tenebrary --remap-path-prefix=$HOME=/build"
PIM_WEB_FEATURES=demo apps/web/build.sh "$out/demo"
rm "$out"/demo/*.gz   # GitHub Pages compresses by itself
sed -i 's|<html lang="en">|<html lang="en" data-demo>|; s|<title>Tenebrary</title>|<title>Tenebrary demo</title>|' "$out/demo/index.html"
grep -q data-demo "$out/demo/index.html"
# The encryption page, from the same file as on GitHub.
repo=https://github.com/eldergod1800/tenebrary/blob/main
{
    sed '/@CONTENT@/,$d' site/encryption.html
    cmark-gfm -e table docs/ENCRYPTION.md | sed "s|href=\"\.\./|href=\"$repo/|g; s|href=\"check-encryption|href=\"$repo/docs/check-encryption|g; s|<table>|<div class=\"wide\" tabindex=\"0\"><table>|; s|</table>|</table></div>|"
    sed '1,/@CONTENT@/d' site/encryption.html
} > "$out/encryption.html"
cp -r site/{index.html,style.css,site.js,fonts,img,pronunciation.mp3} "$out/"
cp packaging/tenebrary.svg "$out/icon.svg"
touch "$out/.nojekyll"
echo tenebrary.tech4mortals.com > "$out/CNAME"   # the address, for GitHub Pages
if grep -rlaF "$HOME" "$out"; then echo "error: these files name your home folder" >&2; exit 1; fi
