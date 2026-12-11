// Windows 용 채팅 가짜 — `fake-claude/session/claude`(node, 켜 둔 세션)를 감싸 unix 의 `cwd-claude` + e2e 가짜가 남기는 기록을 같이 남긴다:
// FAKE_CLAUDE_ARGS_LOG(실행마다 인자 한 줄), FAKE_CLAUDE_CWD_LOG(작업 폴더, --version · auth 제외), FAKE_CLAUDE_PROMPT_LOG(마지막 사용자 질문).
// 진입점은 같은 폴더의 chat-claude.cmd 이다. Windows 미검증(CI 로 확인 예정)
import { appendFileSync, writeFileSync } from "node:fs";
import { createRequire } from "node:module";

const args = process.argv.slice(2);
const { FAKE_CLAUDE_ARGS_LOG: argsLog, FAKE_CLAUDE_CWD_LOG: cwdLog, FAKE_CLAUDE_PROMPT_LOG: promptLog } = process.env;
if (argsLog) appendFileSync(argsLog, args.join(" ").replace(/\r?\n/g, " ") + "\n");

if (args[0] !== "--version" && args[0] !== "auth") {
  if (cwdLog) appendFileSync(cwdLog, process.cwd() + "\n");
  if (promptLog) {
    let buf = "";
    process.stdin.on("data", (d) => {
      const lines = (buf + d).split("\n");
      buf = lines.pop();
      for (const line of lines) {
        try {
          const m = JSON.parse(line);
          if (m.type !== "user") continue;
          const c = m.message.content;
          writeFileSync(promptLog, typeof c === "string" ? c : c.map((b) => b.text).join(" "));
        } catch {}
      }
    });
  }
}
// 세션 가짜가 같은 process.argv 로 돈다
createRequire(import.meta.url)("../fake-claude/session/claude");
