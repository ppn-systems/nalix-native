#!/usr/bin/env bash
# Runs a command while a real Nalix host (tests/Nalix.InteropHost) is listening, for example:
#   tests/with-interop-host.sh npm test --prefix clients/ts
# The command finds the host in NALIX_INTEROP_TCP and NALIX_INTEROP_WS.
set -euo pipefail

root="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
# Below the range the system hands out for outgoing connections, so that no leftover connection holds them.
tcp_port="${NALIX_INTEROP_TCP_PORT:-27310}"
ws_port="${NALIX_INTEROP_WS_PORT:-27312}"
work="$(mktemp -d)"

dotnet build -c Release --nologo -v quiet -clp:ErrorsOnly "$root/Nalix.InteropHost/Nalix.InteropHost.csproj"

# The host reads its standard input and stops when it closes, so it can never outlive this script.
mkfifo "$work/stdin"
(cd "$work" && exec dotnet "$root/Nalix.InteropHost/bin/Release/net10.0/Nalix.InteropHost.dll" "$tcp_port" "$ws_port") \
  <"$work/stdin" >"$work/stdout" 2>"${NALIX_INTEROP_LOG:-$work/stderr}" &
host=$!
exec 9>"$work/stdin"

finish() {
  exec 9>&-
  wait "$host" 2>/dev/null || true
  rm -rf "$work"
}
trap finish EXIT

for _ in $(seq 100); do
  grep -q READY "$work/stdout" && break
  kill -0 "$host" 2>/dev/null || { cat "$work"/std* >&2; exit 1; }
  sleep 0.1
done
grep -q READY "$work/stdout" || { echo "The Nalix host did not start" >&2; exit 1; }

NALIX_INTEROP_TCP="tcp://127.0.0.1:$tcp_port" NALIX_INTEROP_WS="ws://127.0.0.1:$ws_port/ws" "$@" 9>&-
