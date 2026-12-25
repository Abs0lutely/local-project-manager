#!/usr/bin/env bash
set -euo pipefail
test "$#" -eq 1 || { echo "usage: run_scanner_smoke.sh ABS_FORMAL_SCANNER_CRATE"; exit 2; }
scanner="$(cd "$1" && pwd -P)"
adapter="$(cd "$(dirname "$0")/.." && pwd -P)"
# Refuse paths that cannot safely be embedded in Cargo TOML.
[[ "$scanner$adapter" != *'$'* && "$scanner$adapter" != *'"'* && "$scanner$adapter" != *'\'* && "$scanner$adapter" != *$'\n'* ]]
base="$(mktemp -d "${TMPDIR:-/tmp}/pandian-session-evidence-test.XXXXXXXX")"
trap 'rm -rf -- "$base"' EXIT
mkdir -p "$base/driver/src" "$base/one" "$base/two"
for scope in one two; do
  printf '{"name":"synthetic-project","scripts":{"start":"node server.js"}}' > "$base/$scope/package.json"
  printf '// inert source fixture\n' > "$base/$scope/server.js"
done
cp "$adapter/tests/selected_scanner_smoke.rs.fixture" "$base/driver/src/main.rs"
cat > "$base/driver/Cargo.toml" <<TOML
[package]
name="pandian-session-production-scanner-smoke"
version="0.0.0"
edition="2021"
[dependencies]
pandian-scanner={path="$scanner"}
pandian-m1-session-evidence={package="pandian-m1-evidence-v5",path="$adapter"}
TOML
CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$base/driver/target}" cargo run --offline --quiet --manifest-path "$base/driver/Cargo.toml" -- "$base/one" "$base/two"
