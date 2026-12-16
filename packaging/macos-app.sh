#!/bin/sh
set -eu
cd "$(dirname "$0")/.."
mkdir -p build bin
stage=$(mktemp -d "$PWD/build/macapp.XXXXXX")
trap 'rm -rf "$stage"' EXIT
app="$stage/RallyCut.app"
contents="$app/Contents"
mkdir -p "$contents/MacOS" "$contents/Helpers" "$contents/Resources" "$stage/Icon.iconset"
export MACOSX_DEPLOYMENT_TARGET=13.0
cargo build --locked --release -p rallycut-cli --features bundle
cp target/release/rallycut "$contents/Helpers/rallycut"
cp apps/macos/Info.plist "$contents/"
swiftc -target "$(uname -m)-apple-macos13.0" -O -swift-version 5 -parse-as-library -module-cache-path "$PWD/build/swift-modules" apps/macos/RallyCut.swift -o "$contents/MacOS/RallyCut"
swift -module-cache-path "$PWD/build/swift-modules" apps/macos/Icon.swift "$stage/Icon.iconset" "$contents/Resources/RallyCut.icns" "$contents/Resources/TennisBall.png"
codesign --force --sign - "$contents/Helpers/rallycut"
codesign --force --sign - "$app"
codesign --verify --deep --strict "$app"
ditto -c -k --keepParent "$app" "$stage/RallyCut-macos-$(uname -m).zip"
if [ -d bin/RallyCut.app ]; then
    mv bin/RallyCut.app "$stage/previous.app"
fi
mv "$app" bin/
mv "$stage/RallyCut-macos-$(uname -m).zip" bin/
