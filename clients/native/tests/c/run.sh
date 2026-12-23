#!/usr/bin/env bash
# Runs the C test against the shared and the static library. C++ only has to accept the header.
#
# Without an argument the library is built first. With one, it is a folder made by scripts/package-native.py.
set -euo pipefail
[[ $# -gt 0 ]] && package="$(cd "$1" && pwd)"
cd "$(dirname "${BASH_SOURCE[0]}")/../.."

if [[ -n "${package:-}" ]]; then
    include="$package/include" libraries="$package/lib"
    out="$(mktemp -d)"
else
    cargo build --release --quiet
    out="${CARGO_TARGET_DIR:-$PWD/target}/release"
    include="$PWD/include" libraries="$out"
fi

read -ra flags <<< "${CFLAGS:-}"
flags+=(-Wall -Wextra -Werror -pedantic "-I$include" -Itests/c/packets)
sources=(tests/c/interop.c tests/c/packets/packets.c tests/c/packets/packets_client.c)

shared=("-L$libraries" -lnalix "-Wl,-rpath,$libraries")
static=("$libraries/libnalix.a" -lpthread -lm)
case "$(uname)" in
    Linux) static+=(-ldl) ;;
    Darwin) static+=(-framework Security -framework CoreFoundation) ;;
    *)
        flags+=(-D_CRT_SECURE_NO_WARNINGS)
        shared=("$libraries/nalix.dll.lib")
        static=("$libraries/nalix.lib" -lws2_32 -lntdll -luserenv -lbcrypt -ladvapi32 -ldbghelp)
        PATH="$package/bin:$PATH" ;;
esac

"${CC:-cc}" -std=c99 "${flags[@]}" "${sources[@]}" "${shared[@]}" -o "$out/c-interop-shared.exe"
"${CC:-cc}" -std=c99 "${flags[@]}" "${sources[@]}" "${static[@]}" -o "$out/c-interop-static.exe"
echo '#include "packets_client.h"' | "${CXX:-c++}" "${flags[@]}" -x c++ -fsyntax-only -

"$out/c-interop-shared.exe"
"$out/c-interop-static.exe"
