#!/bin/sh
# Package the already built app without rebuilding or publishing it.
set -eu
cd "$(dirname "$0")/.."
app=bin/RallyCut.app
version=$(/usr/libexec/PlistBuddy -c 'Print :CFBundleShortVersionString' "$app/Contents/Info.plist")
tag="v$version"
arch=$(lipo -archs "$app/Contents/MacOS/RallyCut")
[ "$arch" = arm64 ] || { echo "Expected Apple Silicon build" >&2; exit 1; }
name="RallyCut-$tag-macos-$arch.zip"
dir="bin/releases/$tag"
mkdir -p "$dir"
stage=$(mktemp -d "$dir/.prepare.XXXXXX")
trap 'rm -rf "$stage"' EXIT
cp "bin/RallyCut-macos-$arch.zip" "$stage/$name"
ditto -x -k "$stage/$name" "$stage/unpacked"
diff -qr "$app" "$stage/unpacked/RallyCut.app"
codesign --verify --deep --strict "$stage/unpacked/RallyCut.app"
cp "releases/$tag.md" "$stage/notes.md"
(
    cd "$stage"
    shasum -a 256 "$name" > SHA256SUMS
    shasum -a 256 -c SHA256SUMS
)
mv "$stage/$name" "$stage/SHA256SUMS" "$stage/notes.md" "$dir/"
cargo run --quiet --locked -p rallycut-cli --example sign-update -- "$dir/$name"
if [ "${SKIP_DMG:-0}" != 1 ]; then
    ./packaging/macos-dmg.sh
    (cd "$dir" && shasum -a 256 "${name%.zip}.dmg" >> SHA256SUMS && shasum -a 256 -c SHA256SUMS)
fi
echo "Local release candidate in $dir"
