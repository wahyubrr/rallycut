#!/bin/sh
# Requires a logged-in Finder session for the disk image window layout.
set -eu
cd "$(dirname "$0")/.."
app=bin/RallyCut.app
version=$(/usr/libexec/PlistBuddy -c 'Print :CFBundleShortVersionString' "$app/Contents/Info.plist")
arch=$(lipo -archs "$app/Contents/MacOS/RallyCut")
dir="bin/releases/v$version"
mkdir -p "$dir"
stage=$(mktemp -d "$dir/.dmg.XXXXXX")
trap 'rm -rf "$stage"' EXIT
folder="$PWD/$stage/RallyCut"
mkdir "$folder"
ditto "$app" "$folder/RallyCut.app"
ln -s /Applications "$folder/Applications"
codesign --verify --deep --strict "$folder/RallyCut.app"
osascript packaging/dmg-layout.applescript "$folder"
test -s "$folder/.DS_Store"
name="RallyCut-v$version-macos-$arch.dmg"
hdiutil create -volname RallyCut -fs HFS+ -format UDZO -srcfolder "$folder" "$stage/$name"
hdiutil verify "$stage/$name"
mv "$stage/$name" "$dir/"
echo "Created $dir/$name"
