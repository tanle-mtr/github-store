#!/usr/bin/env bash
# Build pure-Rust Android native libraries and package APK with the android/ shell project.
# Does not touch system proxy or global cargo config.
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT_DIR"

ANDROID_SDK="${ANDROID_HOME:-${LOCALAPPDATA:-$HOME/Android}/Sdk}"
NDK_VERSION="${NDK_VERSION:-28.2.13676358}"
NDK_PREBUILT=$(ls -d "$ANDROID_SDK/ndk/$NDK_VERSION/toolchains/llvm/prebuilt/"* 2>/dev/null | head -1 || true)
if [ -z "$NDK_PREBUILT" ]; then
    echo "NDK $NDK_VERSION not found under $ANDROID_SDK/ndk. Set ANDROID_HOME or NDK_VERSION." >&2
    exit 1
fi
NDK_BIN="$NDK_PREBUILT/bin"

echo "Using NDK toolchain bin: $NDK_BIN"
rustup target add aarch64-linux-android x86_64-linux-android

# Temporary target-specific linker overrides (project-local, cleaned on exit or kept in .cargo-android)
export CARGO_TARGET_AARCH64_LINUX_ANDROID_LINKER="$NDK_BIN/aarch64-linux-android26-clang"
export CARGO_TARGET_X86_64_LINUX_ANDROID_LINKER="$NDK_BIN/x86_64-linux-android26-clang"
export CARGO_TARGET_AARCH64_LINUX_ANDROID_AR="$NDK_BIN/llvm-ar"
export CARGO_TARGET_X86_64_LINUX_ANDROID_AR="$NDK_BIN/llvm-ar"

cargo build --release -p github-store --target aarch64-linux-android
cargo build --release -p github-store --target x86_64-linux-android

mkdir -p android/app/src/main/jniLibs/arm64-v8a android/app/src/main/jniLibs/x86_64
cp target/aarch64-linux-android/release/libgithub_store.so android/app/src/main/jniLibs/arm64-v8a/
cp target/x86_64-linux-android/release/libgithub_store.so android/app/src/main/jniLibs/x86_64/

echo "Native libraries placed in android/app/src/main/jniLibs."
if command -v gradle >/dev/null 2>&1; then
    (cd android && gradle assembleDebug)
    echo "APK ready at android/app/build/outputs/apk/debug/app-debug.apk"
else
    echo "Gradle not found in PATH — open android/ in Android Studio and click Run to build APK."
fi
