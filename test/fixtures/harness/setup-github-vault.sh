#!/usr/bin/env bash
# 시험용 비공개 볼트 저장소를 GitHub 에 만든다(멱등). 사용: GH_TOKEN=<token> setup-github-vault.sh [저장소이름]
set -euo pipefail
name="${1:-doki-harness-vault}"
[ -n "${GH_TOKEN:-}" ] || { echo "사용법: GH_TOKEN=<token> $0 [저장소이름(기본 doki-harness-vault)]" >&2; exit 2; }
root="$(cd "$(dirname "$0")/../../.." && pwd)"
skel="$root/resources/vault-kit/projects/doki-app/vault-skeleton"
login="$(gh api user -q .login)"
repo="$login/$name"
if gh repo view "$repo" >/dev/null 2>&1; then echo "이미 있음: $repo (변경 없음)"; exit 0; fi
gh repo create "$repo" --private --description "doki harness test vault (safe to delete)" >/dev/null
tmp="$(mktemp -d)"; trap 'rm -rf "$tmp"' EXIT
cp -R "$skel/." "$tmp/"
[ -f "$tmp/wiki/INDEX.md" ] || { echo "뼈대에 wiki/INDEX.md 없음" >&2; exit 1; }
mkdir -p "$tmp/raw"; [ -n "$(ls -A "$tmp/raw")" ] || touch "$tmp/raw/.gitkeep"
git -C "$tmp" init -q -b main
git -C "$tmp" add -A
git -C "$tmp" -c user.name="doki-harness" -c user.email="doki-harness@users.noreply.github.com" commit -q -m "chore: vault skeleton for doki harness"
# 토큰은 환경 설정(GIT_CONFIG_*)으로만 싣는다 — 인자 · .git/config · 원격 주소에 남지 않는다
basic="$(printf 'x-access-token:%s' "$GH_TOKEN" | base64 | tr -d '\n')"
GIT_TERMINAL_PROMPT=0 GIT_CONFIG_COUNT=2 \
  GIT_CONFIG_KEY_0=credential.helper GIT_CONFIG_VALUE_0= \
  GIT_CONFIG_KEY_1=http.https://github.com/.extraHeader GIT_CONFIG_VALUE_1="AUTHORIZATION: basic $basic" \
  git -C "$tmp" push -q "https://github.com/$repo.git" main
echo "$repo $(git -C "$tmp" rev-parse HEAD)"
