#!/bin/sh
# 하네스 시험을 우분투 컨테이너에서 돈다. 사용: run.sh build | test [cargo test 인자...] | clean
set -eu
here="$(cd "$(dirname "$0")" && pwd)"
repo="$(cd "$here/../../../.." && pwd)"
IMG=doki-harness-linux CTR=doki-harness-linux VT=doki-harness-linux-target VC=doki-harness-linux-cargo
jobs="${CARGO_BUILD_JOBS:-2}"
cmd="${1:-}"; [ $# -gt 0 ] && shift
case "$cmd" in
build)
  docker build -t "$IMG" "$here" ;;
test)
  [ $# -gt 0 ] || set -- --test harness_s01 --test harness_env --test harness_chat --test harness_s01b -- --nocapture
  docker rm -f "$CTR" >/dev/null 2>&1 || true
  # 워크트리는 읽기 전용; 컨테이너 안 /work 로 복사(target·node_modules 제외, .git 포함)
  docker run --rm --name "$CTR" \
    -v "$repo":/src:ro -v "$VT":/target -v "$VC":/cargo \
    -e CARGO_BUILD_JOBS="$jobs" -e CARGO_PROFILE_DEV_DEBUG="${CARGO_PROFILE_DEV_DEBUG:-0}" \
    "$IMG" bash -c '
      set -eu
      rsync -a --exclude target --exclude node_modules /src/ /work/
      cd /work
      git config --global --add safe.directory "*"
      # tauri::generate_context! 가 frontendDist 폴더를 요구한다 — 시험은 화면을 쓰지 않으므로 빈 자리만 둔다
      mkdir -p dist-web && [ -f dist-web/index.html ] || echo "<!doctype html>" > dist-web/index.html
      cargo test --locked --no-fail-fast -p doki "$@"
    ' sh "$@" ;;
clean)
  docker rm -f "$CTR" >/dev/null 2>&1 || true
  docker volume rm "$VT" "$VC" >/dev/null 2>&1 || true
  docker rmi "$IMG" >/dev/null 2>&1 || true ;;
*) echo "usage: $0 build | test [cargo test args...] | clean" >&2; exit 2 ;;
esac
