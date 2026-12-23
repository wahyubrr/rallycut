#!/bin/sh
set -eu
export PATH="$HOME/.cargo/bin:$PATH"
cd "$SRCROOT/../engine"
export CARGO_TARGET_DIR="$PROJECT_TEMP_DIR/rallycut-cargo"
set --
for arch in $ARCHS; do
    case "$PLATFORM_NAME-$arch" in
        iphoneos-arm64) target=aarch64-apple-ios ;;
        iphonesimulator-arm64) target=aarch64-apple-ios-sim ;;
        iphonesimulator-x86_64) target=x86_64-apple-ios ;;
        *) echo "error: Unsupported iOS architecture $arch"; exit 1 ;;
    esac
    if ! ls "$(rustc --target "$target" --print target-libdir)"/libstd-*.rlib >/dev/null 2>&1; then
        echo "error: Missing Rust standard library. Run rustup target add $target in Terminal."
        exit 1
    fi
    cargo build --locked --release --target "$target"
    set -- "$@" "$CARGO_TARGET_DIR/$target/release/librallycut_ios.a"
done
mkdir -p "$BUILT_PRODUCTS_DIR"
xcrun lipo -create "$@" -output "$BUILT_PRODUCTS_DIR/librallycut_ios.a"
