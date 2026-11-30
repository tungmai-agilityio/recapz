#!/usr/bin/env bash
# Checks that scripts/host-install.sh refuses to build without the host config and env file.
# git, pnpm, cargo and launchctl are stubs that fail and HOME is a scratch folder, so a broken guard fails fast
# instead of building and loading a real agent.
cd "$(dirname "$0")/.." || exit 1
fail=0
dir=$(mktemp -d)
trap 'rm -rf "$dir"' EXIT
mkdir "$dir/stub"
for t in git pnpm cargo launchctl; do printf '#!/bin/sh\necho "stub %s called" >&2\nexit 97\n' "$t" >"$dir/stub/$t"; chmod +x "$dir/stub/$t"; done
run() { HOME="$dir" PATH="$dir/stub:$PATH" HOST_CONFIG="$1" HOST_ENV="$2" RECAPZ_HOST_DIR="$dir/host" scripts/host-install.sh 2>&1; }
: >"$dir/config.toml"
out=$(run "$dir/none.toml" "$dir/none.env") && { echo "ran without config and env"; fail=1; }
case "$out" in *"missing $dir/none.toml"*"missing $dir/none.env"*) ;; *) echo "both missing files not named: $out"; fail=1 ;; esac
out=$(run "$dir/config.toml" "$dir/none.env") && { echo "ran without env"; fail=1; }
case "$out" in *"missing $dir/none.env"*) ;; *) echo "missing env not named: $out"; fail=1 ;; esac
case "$out" in *"missing $dir/config.toml"*) echo "present config reported missing"; fail=1 ;; esac
case "$out" in *"stub "*) echo "went past the checks: $out"; fail=1 ;; esac
[ -e "$dir/host" ] && { echo "host folder created before the checks"; fail=1; }
[ "$fail" = 0 ] && echo "host-install: ok"
exit "$fail"
