# opencode 1.19.0 녹화본

`opencode run --format json --agent doki --dir <보관함> -m opencode/big-pickle` 를 실제 계정으로 돌린 stdout 의 JSON 줄(2026-12-08).
`OPENCODE_CONFIG_CONTENT` 로 읽기 전용 에이전트 `doki` 를 넣었다(`crates/doki-engine/src/opencode.rs` 와 같은 모양).

- `run-read-only.jsonl` — "apple.md 를 읽고 요약해": 도구 glob·read, 글은 완성본 한 번(조각 없음).
- `run-bad-model.jsonl` — 없는 모델: `{"type":"error"}` 한 줄, exit 1.

줄인 것: 플러그인이 stdout 에 쓴 JSON 아닌 줄(가짜 CLI 가 한 줄 흉내), 보관함 절대 경로는 `/vault` 로 바꿨다.
