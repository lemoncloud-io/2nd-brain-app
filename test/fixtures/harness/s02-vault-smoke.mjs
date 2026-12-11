// S02 step 3 smoke: the installed Doki app opens a vault given with `--vault`, the installed doki-mcp reads that
// vault over MCP, and doki-mcp's `launch` tool reaches the running app through the launch socket / pipe.
// Usage: node s02-vault-smoke.mjs <install dir> <data dir>. No dependencies. ui-hangul-ignore: developer comment
// Env: S02_TIMEOUT_SECS (default 60) overall wait for the app to open the vault.
//
// Facts this relies on (doki-app sources):
//   - `--vault <dir>` is accepted when the dir exists; no git repo and no marker is required. A dir with every
//     required entry is a "full" vault and open_vault() then creates purpose.md (crates/doki-vault/src/open.rs).
//   - After the vault is attached the app binds the launch socket for it; doki-mcp finds that socket from its own
//     location `<data>/mcp/doki-mcp` (crates/doki-mcp/src/server.rs launch_socket), so doki-mcp is copied there.
//   - `launch` with an undeclared id is answered "unknown" by the app without any confirmation dialog, and only
//     when the vault in the request is the one open in the app (src-tauri/src/launcher.rs).
import { spawn, spawnSync } from "node:child_process";
import { cpSync, existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, statSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, relative, resolve } from "node:path";
import { findApp, mcpName, walk, win } from "./s02-install-smoke.mjs";

const [installArg, dataArg] = process.argv.slice(2);
if (!installArg || !dataArg) {
  console.error("usage: node s02-vault-smoke.mjs <install dir> <data dir>");
  process.exit(2);
}
const install = resolve(installArg);
const data = resolve(dataArg);
const timeoutSecs = Number(process.env.S02_TIMEOUT_SECS ?? 60);
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const list = (dir) => (existsSync(dir) ? walk(dir).map((p) => relative(dir, p).split("\\").join("/")).sort() : []);

let child;
let exitCode;
let exitSignal;
let stderr = "";
let mcp;
const scratch = mkdtempSync(join(tmpdir(), "s02-vault-"));
const vault = join(scratch, "vault");

const kill = (sig) => {
  if (!child || exitCode !== undefined || exitSignal) return;
  if (win) spawnSync("taskkill", ["/PID", String(child.pid), "/T", "/F"]);
  else process.kill(-child.pid, sig);
};
const logTail = () => {
  const f = join(data, "logs", "main.log"); // every line is redacted before it is written (doki-diagnostics log.rs)
  return existsSync(f) ? readFileSync(f, "utf8").trimEnd().split("\n").slice(-40).join("\n") : "(no logs/main.log)";
};
const fail = (msg) => {
  console.error(`FAIL: ${msg}`);
  console.error(`--- logs/main.log (last 40 lines) ---\n${logTail()}`);
  if (stderr.trim()) console.error(`--- app stderr (last 20 lines) ---\n${stderr.trim().split("\n").slice(-20).join("\n")}`);
  mcp?.child.kill();
  kill("SIGKILL");
  rmSync(scratch, { recursive: true, force: true });
  process.exit(1);
};

if (!existsSync(install) || !statSync(install).isDirectory()) fail(`install dir not found: ${install}`);
let found;
try {
  found = findApp(install);
} catch (e) {
  fail(e.message);
}
const exe = join(found.appDir, found.apps.find((n) => /^doki(\.exe)?$/i.test(n)) ?? found.apps[0]);
const installedMcp = join(found.appDir, mcpName);
if (!existsSync(installedMcp)) fail(`${mcpName} missing next to the app executable (${found.appDir})`);

// Test vault: copy of the skeleton bundled in the install (it has no purpose.md yet), else a hand-made full vault.
const skeletonRules = walk(install).find((p) => /vault-skeleton[\\/]VAULT_RULES\.md$/.test(p));
let source = "bundled skeleton";
if (skeletonRules) cpSync(join(skeletonRules, ".."), vault, { recursive: true });
else {
  source = "hand-made (no bundled skeleton found in the install)";
  mkdirSync(join(vault, "wiki"), { recursive: true });
  for (const d of ["raw", "Clippings", "templates"]) mkdirSync(join(vault, d));
  writeFileSync(join(vault, "VAULT_RULES.md"), "# Rules\n");
  writeFileSync(join(vault, "wiki", "INDEX.md"), "# Index\n");
}
// One runnable viewer declaration so doki-mcp offers `launch` (same file the step 1 smoke writes).
mkdirSync(join(vault, "projects", "knowledge-viewer"), { recursive: true });
writeFileSync(
  join(vault, "projects", "knowledge-viewer", "viewers.yml"),
  "viewers:\n  - id: viewer\n    title: Viewer\n    open:\n      kind: server\n      url: http://127.0.0.1:8778/\n    run:\n      cwd: wiki\n      command: [node, start.js]\n",
);
const purposeBefore = existsSync(join(vault, "purpose.md"));
console.log(`test vault: ${source}`);

rmSync(data, { recursive: true, force: true });
mkdirSync(join(data, "mcp"), { recursive: true });
const mcpCopy = join(data, "mcp", mcpName); // where the app keeps its doki-mcp copy; the launch socket is derived from this place
cpSync(installedMcp, mcpCopy);
const installBefore = list(install);

child = spawn(exe, ["--vault", vault], {
  stdio: ["ignore", "ignore", "pipe"],
  env: { ...process.env, DOKI_USER_DATA: data },
  detached: !win,
});
child.stderr.on("data", (d) => (stderr += d));
child.on("exit", (code, signal) => ((exitCode = code), (exitSignal = signal)));
child.on("error", (e) => fail(`could not start ${exe}: ${e.message}`));

// Minimal line-delimited JSON-RPC client over stdio.
const startMcp = () => {
  const c = spawn(mcpCopy, ["--vault", vault], {
    stdio: ["pipe", "pipe", "pipe"],
    env: { ...process.env, DOKI_USER_DATA: data, DOKI_LAUNCH_ANSWER_WAIT_MS: "5000" },
  });
  const pending = new Map();
  let next = 1;
  let buf = "";
  c.stdout.on("data", (d) => {
    buf += d;
    const lines = buf.split("\n");
    buf = lines.pop();
    for (const line of lines.filter((l) => l.trim())) {
      const m = JSON.parse(line);
      pending.get(m.id)?.(m);
    }
  });
  const rpc = (method, params = {}) =>
    new Promise((ok, ko) => {
      const id = next++;
      const timer = setTimeout(() => ko(new Error(`${method}: no answer within 20s`)), 20000);
      pending.set(id, (m) => (clearTimeout(timer), m.error ? ko(new Error(`${method}: ${JSON.stringify(m.error)}`)) : ok(m.result)));
      c.stdin.write(JSON.stringify({ jsonrpc: "2.0", id, method, params }) + "\n");
    });
  const callText = async (name, args = {}) => (await rpc("tools/call", { name, arguments: args })).content.map((x) => x.text).join("");
  return { child: c, rpc, callText, notify: () => c.stdin.write(JSON.stringify({ jsonrpc: "2.0", method: "notifications/initialized" }) + "\n") };
};

let tools;
let docs;
try {
  mcp = startMcp();
  await mcp.rpc("initialize", { protocolVersion: "2025-06-18", capabilities: {}, clientInfo: { name: "s02-smoke", version: "0" } });
  mcp.notify();
  tools = (await mcp.rpc("tools/list")).tools.map((t) => t.name).sort();
  docs = JSON.parse(await mcp.callText("list_documents")).map((d) => d.path);
} catch (e) {
  fail(`doki-mcp: ${e.message}`);
}
if (!tools.includes("launch") || !tools.includes("list_documents")) fail(`unexpected tools: ${tools.join(",")}`);
if (docs.length === 0 || !docs.includes("wiki/INDEX.md")) fail(`list_documents did not show the vault documents (got ${docs.length}: ${docs.slice(0, 5).join(",")})`);

// Wait for the app: the launch socket answers for this vault only after the app attached it.
const started = Date.now();
let answer = "";
let opened = false;
while ((Date.now() - started) / 1000 < timeoutSecs) {
  if (exitCode !== undefined || exitSignal) fail(`app exited early (code ${exitCode}, signal ${exitSignal})`);
  try {
    answer = await mcp.callText("launch", { id: "s02-no-such-tool" });
  } catch (e) {
    answer = e.message;
  }
  if (answer.includes("(unknown)")) {
    opened = true;
    break;
  }
  await sleep(1000);
}
if (!opened) fail(`app did not answer launch for the vault within ${timeoutSecs}s; last answer: ${answer}; launch dir: ${list(join(data, "launch")).join(",") || "(empty)"}`);
const purpose = existsSync(join(vault, "purpose.md"));
if (!purposeBefore && !purpose) fail("launch answered but purpose.md was not created by open_vault (vault kind is not full?)");
console.log(`vault opened: ok (${purposeBefore ? "" : "purpose.md created by open_vault; "}launch socket answered for this vault after ${Math.round((Date.now() - started) / 1000)}s)`);
console.log(`mcp reads vault: ok (${docs.length} documents, tools: ${tools.join(",")})`);
console.log("launch reaches app: ok (undeclared id answered 'unknown' by the running app, no confirmation needed)");

// A file written while the app runs is visible to doki-mcp. The app logs nothing for a watch event, so the watcher itself is not checked.
writeFileSync(join(vault, "wiki", "s02-new-note.md"), "# New note\n\nwritten while Doki runs\n");
let seen = false;
for (let i = 0; i < 10 && !seen; i++) {
  seen = JSON.parse(await mcp.callText("list_documents")).some((d) => d.path === "wiki/s02-new-note.md");
  if (!seen) await sleep(500);
}
if (!seen) fail("a file written into the vault while the app runs is not listed by doki-mcp");
console.log("new file visible to mcp: ok");
console.log("file watch: skipped (the app writes no log line or file for a watch event)");

mcp.child.kill();
kill("SIGTERM");
for (let i = 0; i < 20 && exitCode === undefined && !exitSignal; i++) await sleep(250);
kill("SIGKILL");

const added = list(install).filter((p) => !installBefore.includes(p));
if (added.length) fail(`app or doki-mcp wrote into the install dir: ${added.join(",")}`);
console.log("install dir unchanged: ok");
rmSync(scratch, { recursive: true, force: true });
