#!/usr/bin/env bash
# Builds the library and runs the C test against its shared and its static form. C++ only has to accept the header.
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")/../.."
cargo build --release --quiet
out="${CARGO_TARGET_DIR:-target}/release"
flags=(-Wall -Wextra -Werror -pedantic -Iinclude -Itests/c/packets)
sources=(tests/c/interop.c tests/c/packets/packets.c tests/c/packets/packets_client.c)

system_libs=(-lpthread -lm)
[[ "$(uname)" == Linux ]] && system_libs+=(-ldl)
[[ "$(uname)" == Darwin ]] && system_libs+=(-framework Security -framework CoreFoundation)

"${CC:-cc}" -std=c99 "${flags[@]}" "${sources[@]}" -L"$out" -lnalix -Wl,-rpath,"$PWD/$out" -o "$out/c-interop-shared"
"${CC:-cc}" -std=c99 "${flags[@]}" "${sources[@]}" "$out/libnalix.a" "${system_libs[@]}" -o "$out/c-interop-static"
echo '#include "packets_client.h"' | "${CXX:-c++}" "${flags[@]}" -x c++ -fsyntax-only -

"$out/c-interop-shared"
"$out/c-interop-static"
