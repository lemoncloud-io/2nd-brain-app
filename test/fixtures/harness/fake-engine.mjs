// Windows 에서도 도는 가짜 claude(하네스용) — `fake-claude/e2e/claude`(sh) 중 하네스가 쓰는 길만 node 로 옮겼다:
// --version · auth status · 위키 초안 실행(-p --allowedTools Read,Glob,Grep, 프롬프트는 stdin).
// 변형은 환경변수로 가른다: HARNESS_FAKE_SLEEP_SECS(초안 실행만 늦춘다), FAKE_CLAUDE_CWD_LOG(작업 폴더를 한 줄 남긴다).
// 진입점은 같은 폴더의 *.cmd 이다. Windows 미검증(CI 로 확인 예정)
import { appendFileSync, readFileSync } from "node:fs";

const args = process.argv.slice(2);
const out = (o) => process.stdout.write(JSON.stringify(o) + "\n");
const text = (t) => out({ type: "assistant", message: { content: [{ type: "text", text: t }] } });
const write = (p) => out({ type: "assistant", message: { content: [{ type: "tool_use", name: "Write", input: { file_path: p } }] } });
const page = (name, title, body) => `@@ wiki/${name}.md\n---\ntype: concept\ntopics: []\nstatus: draft\n---\n# ${title}\n\n## Summary\n\n${body}\n`;

if (args[0] === "--version") {
  console.log("2.1.270 (Claude Code)");
} else if (args[0] === "auth") {
  console.log('{"loggedIn":true,"authMethod":"claude.ai","email":"e2e@example.com"}');
} else {
  if (process.env.FAKE_CLAUDE_CWD_LOG) appendFileSync(process.env.FAKE_CLAUDE_CWD_LOG, process.cwd() + "\n");
  if (args.join(" ").includes("--allowedTools Read,Glob,Grep")) {
    const prompt = readFileSync(0, "utf8");
    const secs = Number(process.env.HARNESS_FAKE_SLEEP_SECS ?? 0);
    if (secs > 0) await new Promise((r) => setTimeout(r, secs * 1000));
    if (prompt.includes("Output contract")) {
      out({ type: "system", subtype: "init", session_id: "sess-e2e-draft" });
      write("wiki/keep-page.md");
      write("wiki/drop-page.md");
      text(page("keep-page", "Keep Page", "keep"));
      text(page("drop-page", "Drop Page", "drop"));
      text("e2e ingest done");
      out({ type: "result", subtype: "success", is_error: false });
    }
  }
}
