#!/usr/bin/env bash
# Checks scripts/check.sh: which suites each kind of path picks, and the verdict and exit code with stub tools.
cd "$(dirname "$0")/.." || exit 1
d=$(mktemp -d); trap 'rm -rf "$d"' EXIT
fail=0
plan() { # expected-suites paths...
  got=$(CHECK_FILES=$(printf '%s\n' "${@:2}") FULL='' E2E='' scripts/check.sh --plan | cut -d: -f1 | tr '\n' ' ')
  [ "$got" = "$1" ] || { echo "plan ${*:2}: want '$1', got '$got'"; fail=1; }
}
plan "" docs/spec.md README.md
plan "" CLAUDE.md .claude/agents/code-reviewer.md
plan "fmt clippy rust " crates/llm/src/lib.rs
plan "web-lint web-test " web/src/App.tsx
plan "guards " scripts/backup.sh
plan "guards " .claude/hooks/guard-push.sh
plan "desktop " desktop/src-tauri/src/main.rs
plan "fmt clippy rust web-lint web-test " crates/notetaker/src/lib.rs web/src/App.tsx docs/a.md

rust() { CHECK_FILES=$(printf '%s\n' "$@") FULL='' E2E='' scripts/check.sh --plan | grep '^rust:'; }
[ "$(rust crates/llm/src/a.rs crates/speech/src/b.rs)" = "rust: cargo test -p recapz-llm -p recapz-speech" ] || { echo "per-crate test target: $(rust crates/llm/src/a.rs crates/speech/src/b.rs)"; fail=1; }
[ "$(rust crates/llm/src/a.rs crates/core/migrations/x.sql)" = "rust: cargo test --workspace" ] || { echo "core must test the workspace"; fail=1; }
[ "$(rust Cargo.lock)" = "rust: cargo test --workspace" ] || { echo "Cargo.lock must test the workspace"; fail=1; }

[ "$(CHECK_FILES=web/src/App.tsx scripts/check.sh --plan | grep '^web-lint:')" = "web-lint: pnpm -C web lint && pnpm -C web exec tsc -b" ] || { echo "web-lint must also run tsc -b"; fail=1; }

[ "$(CHECK_FILES=docs/a.md FULL=1 E2E=1 scripts/check.sh --plan | cut -d: -f1 | tr '\n' ' ')" = "fmt clippy rust web-lint web-test guards desktop e2e " ] || { echo "FULL=1 E2E=1 must plan every suite"; fail=1; }

# Verdicts with a stub cargo on a minimal PATH.
mkdir "$d/ok" "$d/bad"
printf '#!/bin/sh\nexit 0\n' >"$d/ok/cargo"
printf '#!/bin/sh\necho "error[E0308]: mismatched types"\nexit 101\n' >"$d/bad/cargo"
chmod +x "$d/ok/cargo" "$d/bad/cargo"
run() { CHECK_FILES=$2 FULL='' E2E='' PATH="$1:/usr/bin:/bin" scripts/check.sh >"$d/out" 2>&1; echo $?; }

[ "$(run "$d/ok" docs/a.md)" = 0 ] && grep -q '^Not run: docs only, no tests run$' "$d/out" || { echo "docs only: $(cat "$d/out")"; fail=1; }
[ "$(run "$d/ok" crates/llm/src/a.rs)" = 0 ] && grep -q '^STATUS: PASS$' "$d/out" && grep -q '^Checks: 3/3$' "$d/out" || { echo "pass: $(cat "$d/out")"; fail=1; }
[ "$(run "$d/bad" crates/llm/src/a.rs)" = 1 ] && grep -q '^STATUS: FAIL$' "$d/out" && grep -q '^Checks: 0/3$' "$d/out" \
  && grep -q 'cargo fmt --check | n/a | error\[E0308\]: mismatched types | log: /tmp/recapz-check/' "$d/out" || { echo "fail: $(cat "$d/out")"; fail=1; }
[ "$(run "$d/empty" crates/llm/src/a.rs)" = 2 ] && grep -q '^STATUS: ERROR$' "$d/out" && grep -q 'cargo not found' "$d/out" || { echo "error: $(cat "$d/out")"; fail=1; }
exit $fail
