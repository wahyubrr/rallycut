#!/bin/sh
set -eu
cd "$(dirname "$0")/.."
ai=false
tracknet=false
zip=true
for arg in "$@"; do
    case "$arg" in
        --player-ai) ai=true ;;
        --tracknet) ai=true; tracknet=true ;;
        --no-zip) zip=false ;;
        *) echo "Usage: $0 [--player-ai] [--tracknet] [--no-zip]" >&2; exit 2 ;;
    esac
done
mkdir -p build bin
stage=$(mktemp -d "$PWD/build/macapp.XXXXXX")
trap 'rm -rf "$stage"' EXIT
app="$stage/RallyCut.app"
contents="$app/Contents"
mkdir -p "$contents/MacOS" "$contents/Helpers" "$contents/Resources" "$stage/Icon.iconset"
export MACOSX_DEPLOYMENT_TARGET=13.0
unset RALLYCUT_ORT_DIR
if "$ai"; then
    test "$(uname -m)" = arm64 || { echo "Smart AI requires the Apple Silicon runtime" >&2; exit 1; }
    export RALLYCUT_ORT_DIR="$PWD/models/onnxruntime-osx-arm64-1.22.0"
    model=models/yolo11n-pose.onnx
    echo "84159992482a6011cea95f352180cdef6088808c11872a823e2f2a868a31d0b9  $model" | shasum -a 256 -c -
    mkdir -p "$contents/Frameworks" "$contents/Resources/ONNXRuntime"
    cp "$model" "$contents/Resources/"
    if "$tracknet"; then
        cp models/tracknet-ball.onnx "$contents/Resources/"
    fi
    cp "$RALLYCUT_ORT_DIR/LICENSE" "$RALLYCUT_ORT_DIR/ThirdPartyNotices.txt" "$contents/Resources/ONNXRuntime/"
    lib=libonnxruntime.1.22.0.dylib
    cp "$RALLYCUT_ORT_DIR/lib/$lib" "$contents/Frameworks/"
    codesign --force --sign - "$contents/Frameworks/$lib"
fi
cargo build --locked --release -p rallycut-cli --features bundle
cp target/release/rallycut "$contents/Helpers/rallycut"
cp apps/macos/Info.plist "$contents/"
swiftc -target "$(uname -m)-apple-macos13.0" -O -swift-version 5 -parse-as-library -module-cache-path "$PWD/build/swift-modules" apps/macos/RallyCut.swift -o "$contents/MacOS/RallyCut"
swift -module-cache-path "$PWD/build/swift-modules" apps/macos/Icon.swift "$stage/Icon.iconset" "$contents/Resources/RallyCut.icns"
codesign --force --sign - "$contents/Helpers/rallycut"
codesign --force --sign - "$app"
codesign --verify --deep --strict "$app"
if "$zip"; then ditto -c -k --keepParent "$app" "$stage/RallyCut-macos-$(uname -m).zip"; fi
if [ -d bin/RallyCut.app ]; then
    mv bin/RallyCut.app "$stage/previous.app"
fi
mv "$app" bin/
if "$zip"; then mv "$stage/RallyCut-macos-$(uname -m).zip" bin/; fi
