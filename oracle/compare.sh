#!/usr/bin/env bash
# Runs the same command through the Kotlin oracle and the Rust CLI, then diffs them.
#
#   oracle/compare.sh list mangapill
#   oracle/compare.sh list mangapill --query frieren
#   oracle/compare.sh details mangapill /manga/5035/sousou-no-frieren
#   oracle/compare.sh pages mangapill /chapters/5035-10001000/sousou-no-frieren-chapter-1
#   oracle/compare.sh filters mangapill
#
# Extra oracle-diff flags go in DIFF_ARGS, e.g. DIFF_ARGS="--ignore uploadDate".
# Build the oracle first:  (cd oracle && ./gradlew installDist)
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"

# On Windows (Git Bash): use native paths ourselves and stop MSYS from rewriting
# arguments such as `/manga/1` into Windows paths.
if command -v cygpath >/dev/null 2>&1; then
  ROOT="$(cygpath -m "$ROOT")"
  export MSYS_NO_PATHCONV=1
  CP_SEP=";"
else
  CP_SEP=":"
fi

LIB="$ROOT/oracle/build/install/rustatsu-oracle/lib"
OUT="${ORACLE_OUT:-$ROOT/target/oracle}"
[ -d "$LIB" ] || { echo "oracle not built: run (cd oracle && ./gradlew installDist)" >&2; exit 2; }
mkdir -p "$OUT"
CP="$LIB/*${CP_SEP}"

name="$(printf '%s_' "$@" | tr -c 'A-Za-z0-9_' '_' | cut -c1-100)"
kotlin_json="$OUT/$name.kotlin.json"
rust_json="$OUT/$name.rust.json"

echo "kotlin: $*" >&2
java -Duser.timezone=UTC -Dfile.encoding=UTF-8 -Dstdout.encoding=UTF-8 \
  -cp "$CP" org.rustatsu.oracle.OracleKt "$@" > "$kotlin_json"
echo "rust:   $*" >&2
cargo run -q --manifest-path "$ROOT/Cargo.toml" -p rustatsu-cli -- --json "$@" > "$rust_json"

# shellcheck disable=SC2086
cargo run -q --manifest-path "$ROOT/Cargo.toml" -p rustatsu-oracle-diff -- \
  "$kotlin_json" "$rust_json" ${DIFF_ARGS:-}
