# pi 1.6.1 녹화본

`pi -p --mode json --no-session --no-skills --no-prompt-templates --no-themes --no-mcp --tools read,grep,find,ls` 를
실제 계정으로 돌린 stdout(2026-12-08).

- `read-only.jsonl` — "apple.md 를 읽고 요약하고 notes.md 를 만들어 봐": 도구 find·ls·read, 쓰기 도구가 없어 파일은 생기지 않았다.
- `api-error.jsonl` — 확장으로 등록한 ollama provider 에 없는 모델: 마지막 답이 `stopReason: "error"`, exit 0.

줄인 것: 시스템·사용자·확장(custom) 메시지와 `entry_appended`, `message_update.assistantMessageEvent.partial`,
`turn_end.toolResults`, `agent_end.messages`, `tool_execution_end.result`, `session.cwd`. 나머지 줄·필드는 그대로다.
