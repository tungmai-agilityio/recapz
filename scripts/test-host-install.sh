#!/usr/bin/env bash
# Checks that scripts/host-install.sh refuses to build without the host config and env file.
cd "$(dirname "$0")/.." || exit 1
fail=0
dir=$(mktemp -d)
: >"$dir/config.toml"
out=$(HOST_CONFIG="$dir/none.toml" HOST_ENV="$dir/none.env" RECAPZ_HOST_DIR="$dir/host" scripts/host-install.sh 2>&1) && { echo "ran without config and env"; fail=1; }
case "$out" in *"missing $dir/none.toml"*"missing $dir/none.env"*) ;; *) echo "both missing files not named: $out"; fail=1 ;; esac
out=$(HOST_CONFIG="$dir/config.toml" HOST_ENV="$dir/none.env" RECAPZ_HOST_DIR="$dir/host" scripts/host-install.sh 2>&1) && { echo "ran without env"; fail=1; }
case "$out" in *"missing $dir/none.env"*) ;; *) echo "missing env not named: $out"; fail=1 ;; esac
case "$out" in *"missing $dir/config.toml"*) echo "present config reported missing"; fail=1 ;; esac
[ -e "$dir/host" ] && { echo "host folder created before the checks"; fail=1; }
[ "$fail" = 0 ] && echo "host-install: ok"
exit "$fail"
