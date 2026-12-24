#!/usr/bin/env bash
# Generates again all code in this repository that comes from NxProto. Run it after a change to a generator or to one of
# the contracts below. The CI fails when the result differs from what is committed.
#
# Uses the tool in this repository, or the program that NXPROTO names.
set -euo pipefail

root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT

# Generates code for a project, whose packages have to be there to read it.
nxproto() {
  dotnet restore "$1"
  if [ -n "${NXPROTO:-}" ]; then
    "$NXPROTO" "$@"
  else
    dotnet run --project "$root/nxproto/src/NxProto" -c Release -- "$@"
  fi
}

examples="$root/examples"
nxproto "$examples/contracts/Chat.Contracts.csproj" --c "$examples/c" --rust "$examples/rust" --ts "$examples/ts" \
  --python "$examples/python"

nxproto "$root/tests/Nalix.InteropHost/Nalix.InteropHost.csproj" --c "$work/c" --rust "$work/rust" --ts "$work/ts" \
  --python "$work/python"
cp "$work"/c/include/* "$work"/c/src/* "$root/clients/native/tests/c/packets/"
cp "$work"/rust/src/* "$root/clients/native/tests/packets/"
cp "$work"/ts/src/* "$root/clients/ts/tests/packets/"
cp "$work"/python/src/* "$root/clients/python/tests/"
