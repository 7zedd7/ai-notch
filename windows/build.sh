#!/bin/bash
# Builds ai-notch.exe on Linux. TOOLS holds Rust with its Windows part, llvm-mingw, and cairo built with cross.ini.
set -eu
TOOLS=${TOOLS:-$HOME/.local/share/ai-notch-windows-tools}
export RUSTUP_HOME=$TOOLS/rustup CARGO_HOME=${CARGO_HOME:-$HOME/.cargo} PATH=$TOOLS/cargo/bin:$TOOLS/llvm/bin:$PATH
export PKG_CONFIG_ALLOW_CROSS=1 PKG_CONFIG_LIBDIR=$TOOLS/lib/lib/pkgconfig SYSTEM_DEPS_LINK=static
export CARGO_TARGET_X86_64_PC_WINDOWS_GNULLVM_LINKER=x86_64-w64-mingw32-clang
cd "$(dirname "$0")/.."
mkdir -p target
version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
printf '#define NUMBERS %s\n#define VERSION "%s"\n#include "../windows/ai-notch.rc"\n' "${version//./,}" "$version" > target/ai-notch.rc
x86_64-w64-mingw32-windres -I windows target/ai-notch.rc target/ai-notch.rc.o
export CARGO_TARGET_X86_64_PC_WINDOWS_GNULLVM_RUSTFLAGS="-C target-feature=+crt-static -C link-arg=$PWD/target/ai-notch.rc.o --remap-path-prefix=$HOME=~"
cargo "${@:-build}" --release --target x86_64-pc-windows-gnullvm
