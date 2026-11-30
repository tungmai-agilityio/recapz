#!/usr/bin/env bash
# Checks .claude/hooks/guard-push.sh and scripts/git-hooks/pre-push and pre-commit against known commands and refs.
cd "$(dirname "$0")/.." || exit 1
fail=0 n=0
guard() { # expected-exit command
  n=$((n + 1))
  jq -n --arg c "$2" '{tool_input: {command: $c}}' | .claude/hooks/guard-push.sh 2>/dev/null
  got=$?
  [ "$got" = "$1" ] || { echo "guard-push: want $1, got $got: $2"; fail=1; }
}
prepush() { # expected-exit remote-ref
  n=$((n + 1))
  echo "refs/heads/x 0000000000000000000000000000000000000000 $2 def" | scripts/git-hooks/pre-push 2>/dev/null
  got=$?
  [ "$got" = "$1" ] || { echo "pre-push: want $1, got $got: $2"; fail=1; }
}
precommit() { # expected-exit author-email committer-email
  n=$((n + 1))
  GIT_AUTHOR_NAME=t GIT_COMMITTER_NAME=t GIT_AUTHOR_EMAIL=$2 GIT_COMMITTER_EMAIL=$3 scripts/git-hooks/pre-commit 2>/dev/null
  got=$?
  [ "$got" = "$1" ] || { echo "pre-commit: want $1, got $got: $2 / $3"; fail=1; }
}
guard 0 'git push -u origin chore/guard-force-push'
guard 0 'git push --force-with-lease origin feat/x'
guard 0 'git push -u --force-with-lease origin feat/x'
guard 0 'git push --force-with-lease --force-if-includes origin feat/x'
guard 0 'git push origin feat/maintenance'
guard 0 'git config --get core.hooksPath'
guard 0 'git config core.hooksPath scripts/git-hooks'
guard 0 'grep -n hooksPath Makefile'
guard 0 'cargo test -p core'
guard 0 'git commit -m "docs: explain core.hooksPath"'
guard 0 'git log --grep hooksPath'
guard 0 'git config --list'
guard 2 'if true; then git push -f; fi'
guard 2 '(git push -f origin feat/x)'
guard 2 'env git push -f origin feat/x'
guard 2 '/usr/bin/git push -f origin feat/x'
guard 2 'git push	-f origin feat/x'
guard 2 'git push origin "main"'
guard 2 'git config core.hookspath /dev/null'
guard 2 'git push --force origin feat/x'
guard 2 'git push -f origin feat/x'
guard 2 'git push -uf origin feat/x'
guard 2 'git push origin feat/x --force'
guard 2 'git push --mirror origin'
guard 2 'git push origin +feat/x'
guard 2 'git push origin main'
guard 2 'git push origin HEAD:main'
guard 2 'git push origin feat/x:refs/heads/main'
guard 2 'git push --force-with-lease origin main'
guard 2 'git push origin --delete main'
guard 2 'git -C web push -f origin feat/x'
guard 2 'cd web && git push --force origin feat/x'
guard 2 'git push --no-verify origin feat/x'
guard 2 'git -c core.hooksPath=/dev/null push origin feat/x'
guard 2 'git config --unset core.hooksPath'
prepush 0 refs/heads/feat/x
prepush 0 refs/heads/main-notes
prepush 1 refs/heads/main
desktop_gate() { # expected-exit path-changed fake-make-exit [unfetched]: pushes a new branch through the hook in a scratch repo
  n=$((n + 1))
  d=$(mktemp -d) && root=$PWD
  (cd "$d" && git init -q && git -c user.name=t -c user.email=t@t commit -q --allow-empty -m a && git update-ref refs/remotes/origin/main HEAD \
    && mkdir -p "$(dirname "$2")" && touch "$2" && git add . && git -c user.name=t -c user.email=t@t commit -q -m b \
    && mkdir bin && printf '#!/bin/sh\nexit %s\n' "$3" > bin/make && chmod +x bin/make \
    && echo "refs/heads/x $(git rev-parse HEAD) refs/heads/x $([ -n "$4" ] && echo 1111111111111111111111111111111111111111 || echo 0000000000000000000000000000000000000000)" | PATH="$d/bin:$PATH" "$root/scripts/git-hooks/pre-push" 2>/dev/null)
  got=$?
  rm -rf "$d"
  [ "$got" = "$1" ] || { echo "pre-push desktop gate: want $1, got $got: $2 (make exits $3)"; fail=1; }
}
desktop_gate 1 desktop/src-tauri/src/main.rs 1
desktop_gate 0 desktop/src-tauri/src/main.rs 0
desktop_gate 0 crates/server/src/x.rs 1
desktop_gate 1 crates/server/src/x.rs 1 unfetched # remote commit missing locally: fail closed
precommit 0 a@asnet.com.vn b@asnet.com.vn
precommit 0 1+tungmai-agilityio@users.noreply.github.com a@asnet.com.vn
precommit 1 a@asnet.com.vn someone@gmail.com
precommit 1 someone@gmail.com a@asnet.com.vn
[ "$n" = 46 ] || { echo "ran $n cases, want 46"; fail=1; }
[ "$fail" = 0 ] && echo "push guards: $n cases pass"
exit "$fail"
