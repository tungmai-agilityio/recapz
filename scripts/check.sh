#!/usr/bin/env bash
# Runs the checks a change needs and prints one compact verdict block. Suites come from the changed paths
# (origin/main...HEAD plus uncommitted and untracked files); FULL=1 runs every suite, E2E=1 adds the browser tests.
# CHECK_FILES (newline-separated paths) replaces the diff; --plan prints the chosen suites and exits.
# Full output of each suite goes to /tmp/recapz-check/<sha>/<suite>.log. Exit 0 PASS, 1 FAIL, 2 ERROR.
cd "$(dirname "$0")/.." || exit 2

if [ -n "${CHECK_FILES+x}" ]; then
  files=$CHECK_FILES
else
  base=$(git merge-base origin/main HEAD 2>/dev/null) || { echo "STATUS: ERROR"; echo "Not run: all (no origin/main; run git fetch)"; exit 2; }
  files=$(git diff --name-only "$base"; git ls-files --others --exclude-standard)
fi

suites="" crates="" workspace=""
add() { case " $suites " in *" $1 "*) ;; *) suites="$suites $1" ;; esac; }
pkg() { awk '/^\[package\]/{p=1} p && /^name *=/{gsub(/[" ]/, "", $0); sub(/^name=/, "", $0); print; exit}' "crates/$1/Cargo.toml"; }

if [ -n "$FULL" ]; then
  suites=" fmt clippy rust web-lint web-test guards desktop" workspace=1
else
  while IFS= read -r p; do
    [ -n "$p" ] || continue
    case "$p" in
      docs/* | README.md) ;;
      Cargo.toml | Cargo.lock | crates/core/* | crates/server/*) workspace=1; add fmt; add clippy; add rust ;;
      crates/*/*)
        c=${p#crates/}; c=${c%%/*}
        if [ -f "crates/$c/Cargo.toml" ]; then
          case " $crates " in *" $c "*) ;; *) crates="$crates $c" ;; esac
        else workspace=1; fi
        add fmt; add clippy; add rust ;;
      web/*) add web-lint; add web-test ;;
      scripts/* | .claude/hooks/* | Makefile | .github/*) add guards ;;
      desktop/*) add desktop ;;
      *) ;; # other Markdown, .claude/ agents and skills, config: nothing to run
    esac
  done <<EOF
$files
EOF
fi
[ -n "$E2E" ] && add e2e

rust_target="--workspace"
if [ -z "$workspace" ] && [ -n "$crates" ]; then
  rust_target=""
  for c in $crates; do rust_target="$rust_target -p $(pkg "$c")"; done
  rust_target=${rust_target# }
fi

cmd() {
  case "$1" in
    fmt) echo "cargo fmt --check" ;;
    clippy) echo "cargo clippy --workspace --all-targets -- -D warnings" ;;
    rust) echo "cargo test $rust_target" ;;
    web-lint) echo "pnpm -C web lint && pnpm -C web exec tsc -b" ;;
    web-test) echo "pnpm -C web test" ;;
    guards) echo 'rc=0; for s in scripts/test-*.sh; do "$s" || rc=1; done; exit $rc' ;; # every guard runs even after one fails
    desktop) echo "make desktop-check" ;;
    e2e) echo "pnpm -C web e2e" ;;
  esac
}

if [ "$1" = "--plan" ]; then
  for s in $suites; do echo "$s: $(cmd "$s")"; done
  exit 0
fi

sha=$(git rev-parse --short HEAD)
dirty=no; [ -n "$(git status --porcelain)" ] && dirty=yes
if [ -z "$suites" ]; then
  printf 'STATUS: PASS\nCommit: %s\nDirty: %s\nChecks: 0/0\nSkipped: 0\nNot run: docs only, no tests run\nFailures: None\n' "$sha" "$dirty"
  exit 0
fi

logs=/tmp/recapz-check/$sha
mkdir -p "$logs" || exit 2
total=0 passed=0 failures="" excerpts="" errored=""
for s in $suites; do
  total=$((total + 1))
  c=$(cmd "$s")
  tool=${c%% *}
  if [ "$s" != guards ] && ! command -v "$tool" >/dev/null 2>&1; then
    errored="$errored $s"
    failures="$failures  $s | n/a | $tool not found | log: none"$'\n'
    continue
  fi
  bash -c "$c" >"$logs/$s.log" 2>&1
  rc=$?
  if [ "$rc" = 0 ]; then
    passed=$((passed + 1))
  else
    first=$(grep -m1 -E 'error|FAILED|panicked|failed|✗|FAIL|want ' "$logs/$s.log" | cut -c1-160)
    failures="$failures  $c | n/a | ${first:-exit $rc} | log: $logs/$s.log"$'\n'
    excerpts="$excerpts--- $s (first 20 error lines)"$'\n'"$(grep -E 'error|FAILED|panicked|failed|✗|FAIL|want |-->' "$logs/$s.log" | head -20 | cut -c1-200)"$'\n'
  fi
done

# A real failure wins over a missing tool; a missing tool alone means the checks could not run.
status=PASS code=0
[ -n "$errored" ] && { status=ERROR; code=2; }
[ -n "$excerpts" ] && { status=FAIL; code=1; }
notrun="None"; [ -z "$E2E" ] && notrun="e2e (CI only; E2E=1 runs it)"
[ -n "$errored" ] && notrun="$notrun;$errored (tool missing)"

echo "STATUS: $status"
echo "Commit: $sha"
echo "Dirty: $dirty"
echo "Checks: $passed/$total"
echo "Skipped: 0"
echo "Not run: $notrun"
if [ -z "$failures" ]; then echo "Failures: None"; else printf 'Failures (max 10):\n%s' "$(printf '%s' "$failures" | head -10)"; echo; printf '%s' "$excerpts"; fi
exit $code
