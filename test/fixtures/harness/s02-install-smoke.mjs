// S02 step 1 smoke: an installed Doki (release installer output) has the app binary and doki-mcp,
// doki-mcp answers MCP tools/list over stdio, and the install dir is separate from the data dir.
// Usage: node s02-install-smoke.mjs <install dir> <data dir>. No dependencies. ui-hangul-ignore: developer comment
import { spawn } from "node:child_process";
import { existsSync, mkdirSync, mkdtempSync, readdirSync, rmSync, statSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join, relative, resolve, sep } from "node:path";
import { fileURLToPath } from "node:url";

export const win = process.platform === "win32";
export const mcpName = win ? "doki-mcp.exe" : "doki-mcp";

export const walk = (dir) =>
  readdirSync(dir, { withFileTypes: true }).flatMap((e) => {
    const p = join(dir, e.name);
    return e.isDirectory() ? walk(p) : [p];
  });

// macOS: Doki.app/Contents/MacOS/. Windows: the install dir itself. Fall back to scanning for the file.
// Returns { appDir, apps } (apps = executable names); throws Error when nothing is found.
export const findApp = (install) => {
  const macDir = join(install, "Doki.app", "Contents", "MacOS");
  const found = existsSync(macDir) ? undefined : walk(install).find((p) => p.endsWith(sep + mcpName));
  const appDir = existsSync(macDir) ? macDir : found && dirname(found);
  if (!appDir) throw new Error(`no app directory with ${mcpName} under ${install}`);
  const isExe = (n) => (win ? /\.exe$/i.test(n) && !/^(uninstall|doki-mcp)/i.test(n) : n !== mcpName && !n.startsWith("."));
  const apps = readdirSync(appDir).filter((n) => isExe(n) && statSync(join(appDir, n)).isFile());
  if (apps.length === 0) throw new Error(`no app executable in ${appDir}`);
  return { appDir, apps };
};

// Run the checks only when executed directly, so other harness scripts can import findApp.
if (process.argv[1] && resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
const [installArg, dataArg] = process.argv.slice(2);
if (!installArg || !dataArg) {
  console.error("usage: node s02-install-smoke.mjs <install dir> <data dir>");
  process.exit(2);
}
const install = resolve(installArg);
const data = resolve(dataArg);
const fail = (msg) => {
  console.error(`FAIL: ${msg}`);
  process.exit(1);
};

if (!existsSync(install) || !statSync(install).isDirectory()) fail(`install dir not found: ${install}`);

let appDir;
try {
  ({ appDir } = findApp(install));
} catch (e) {
  fail(e.message);
}
console.log("installed app: ok");

const mcp = join(appDir, mcpName);
if (!existsSync(mcp)) fail(`${mcpName} missing next to the app executable (${appDir})`);
console.log("doki-mcp: ok");

// Throwaway vault with one runnable viewer entry, so `launch` is offered too.
const vault = mkdtempSync(join(tmpdir(), "s02-vault-"));
mkdirSync(join(vault, "wiki"), { recursive: true });
writeFileSync(join(vault, "wiki", "note.md"), "# Note\n\nhello\n");
mkdirSync(join(vault, "projects", "knowledge-viewer"), { recursive: true });
writeFileSync(
  join(vault, "projects", "knowledge-viewer", "viewers.yml"),
  "viewers:\n  - id: viewer\n    title: Viewer\n    open:\n      kind: server\n      url: http://127.0.0.1:8778/\n    run:\n      cwd: wiki\n      command: [node, start.js]\n",
);

mkdirSync(data, { recursive: true });
const before = walk(install).map((p) => relative(install, p)).sort();

// Line-delimited JSON-RPC over stdio (same framing as crates/doki-mcp/tests/stdio_server.rs).
const listTools = () =>
  new Promise((ok, ko) => {
    const child = spawn(mcp, ["--vault", vault], { stdio: ["pipe", "pipe", "pipe"], env: { ...process.env, DOKI_USER_DATA: data } });
    const timer = setTimeout(() => {
      child.kill();
      ko(new Error("no tools/list answer within 15s"));
    }, 15000);
    let buf = "";
    let stderr = "";
    child.stderr.on("data", (d) => (stderr += d));
    child.on("error", (e) => (clearTimeout(timer), ko(e)));
    child.on("exit", (code) => code !== null && !buf.includes('"id":2') && (clearTimeout(timer), ko(new Error(`doki-mcp exited ${code}: ${stderr.trim()}`))));
    const send = (m) => child.stdin.write(JSON.stringify(m) + "\n");
    child.stdout.on("data", (d) => {
      buf += d;
      for (const line of buf.split("\n")) {
        if (!line.trim()) continue;
        const m = JSON.parse(line);
        if (m.id === 1) {
          send({ jsonrpc: "2.0", method: "notifications/initialized" });
          send({ jsonrpc: "2.0", id: 2, method: "tools/list", params: {} });
        } else if (m.id === 2) {
          clearTimeout(timer);
          child.kill();
          ok(m.result.tools.map((t) => t.name).sort());
        }
      }
      buf = buf.slice(buf.lastIndexOf("\n") + 1);
    });
    send({ jsonrpc: "2.0", id: 1, method: "initialize", params: { protocolVersion: "2025-06-18", capabilities: {}, clientInfo: { name: "s02-smoke", version: "0" } } });
  });

let tools;
try {
  tools = await listTools();
} catch (e) {
  fail(`doki-mcp tools/list: ${e.message}`);
} finally {
  rmSync(vault, { recursive: true, force: true });
}
const missing = ["backlinks", "list_documents", "read_document", "search"].filter((n) => !tools.includes(n));
if (missing.length) fail(`tools missing: ${missing.join(",")} (got ${tools.join(",")})`);
console.log(`tools: ${tools.join(",")}`);

const inside = (a, b) => a === b || a.startsWith(b + sep);
if (inside(install, data) || inside(data, install)) fail(`install dir and data dir overlap: ${install} / ${data}`);
const after = walk(install).map((p) => relative(install, p)).sort();
const added = after.filter((p) => !before.includes(p));
if (added.length) fail(`doki-mcp wrote into the install dir: ${added.join(",")}`);
console.log("install dir != data dir: ok");
}
