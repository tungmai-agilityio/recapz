#!/usr/bin/env bash
# Usage: scripts/host-install.sh   (macOS; `make host-install`)
# Builds origin/main in a scratch copy, installs it into the host folder and (re)starts it as a launchd agent,
# next to `make dev` on the same Mac. The host keeps its own config, secrets, port and data:
#   config.host.toml  copy of config.example.toml with base_url = the public URL, bind = 127.0.0.1:8090,
#                     dev_login = false; a relative data_dir is inside the host folder
#   .env.host         the host's RECAPZ_* keys, same format as .env
# Both stay git-ignored in the repo root and are copied (mode 600) into the host folder. Nothing secret goes in the plist.
set -euo pipefail
cd "$(dirname "$0")/.."
config=${HOST_CONFIG:-config.host.toml}
envfile=${HOST_ENV:-.env.host}
dir=${RECAPZ_HOST_DIR:-$HOME/Library/Application Support/Recapz}
label=com.recapz.host
plist=$HOME/Library/LaunchAgents/$label.plist

missing=0
[ -f "$config" ] || { echo "missing $config: copy config.example.toml, set base_url to the public URL, bind = \"127.0.0.1:8090\", dev_login = false" >&2; missing=1; }
[ -f "$envfile" ] || { echo "missing $envfile: put the host's RECAPZ_* keys there (same format as .env)" >&2; missing=1; }
[ "$missing" = 0 ] || exit 1

# Build main, not the working tree, so unmerged work never reaches the host. The cargo target dir is kept between runs.
git fetch -q origin main
src=$(mktemp -d)
trap 'rm -rf "$src"' EXIT
git archive origin/main | tar -x -C "$src"
pnpm -C "$src/web" install --frozen-lockfile --silent
pnpm -C "$src/web" build
target=$HOME/Library/Caches/Recapz/host-target
CARGO_TARGET_DIR=$target cargo build --release -p recapz-server --manifest-path "$src/Cargo.toml"

mkdir -p "$dir/bin" "$dir/logs" "$(dirname "$plist")"
chmod 700 "$dir" # data, logs and the secret copies sit here
cp "$target/release/recapz-server" "$dir/bin/recapz-server.new"
mv "$dir/bin/recapz-server.new" "$dir/bin/recapz-server" # a rename: the running binary is never half-written
install -m 600 "$config" "$dir/config.toml"
install -m 600 "$envfile" "$dir/env"

# Relative paths only inside `sh -c`: the folder name has a space. launchd cannot read an env file, so the shell loads it.
cat >"$plist" <<EOF
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>Label</key><string>$label</string>
  <key>WorkingDirectory</key><string>$dir</string>
  <key>ProgramArguments</key>
  <array><string>/bin/sh</string><string>-c</string><string>set -a; . ./env; set +a; RECAPZ_CONFIG=./config.toml exec ./bin/recapz-server</string></array>
  <key>EnvironmentVariables</key>
  <dict><key>PATH</key><string>/opt/homebrew/bin:/usr/local/bin:/usr/bin:/bin:/usr/sbin:/sbin</string></dict>
  <key>RunAtLoad</key><true/>
  <key>KeepAlive</key><true/>
  <key>StandardOutPath</key><string>$dir/logs/recapz.log</string>
  <key>StandardErrorPath</key><string>$dir/logs/recapz.log</string>
</dict>
</plist>
EOF
plutil -lint -s "$plist"
svc=gui/$(id -u)/$label
launchctl bootout "$svc" 2>/dev/null || true
for _ in $(seq 1 20); do launchctl print "$svc" >/dev/null 2>&1 || break; sleep 0.5; done # bootout returns before unload ends
launchctl bootstrap "gui/$(id -u)" "$plist"

port=$(awk -F'"' '/^bind[[:space:]]*=/{split($2, a, ":"); print a[2]}' "$dir/config.toml")
for _ in $(seq 1 30); do
  curl -sf -o /dev/null "http://127.0.0.1:${port:-8090}/" && { echo "host running main $(git rev-parse --short origin/main) on 127.0.0.1:${port:-8090}"; exit 0; }
  sleep 1
done
echo "host did not answer on 127.0.0.1:${port:-8090} after 30 s: see $dir/logs/recapz.log" >&2
exit 1
