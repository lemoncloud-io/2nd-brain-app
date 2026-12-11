// S02 step 2 smoke: launch the installed Doki app itself with an empty DOKI_USER_DATA and check that the
// first run happened without a human: the process stays alive, the first-run files appear in the data
// dir, the install dir is untouched, and the real per-user data dir is not created (no env leak).
// Usage: node s02-first-run-smoke.mjs <install dir> <data dir>. No dependencies. ui-hangul-ignore: developer comment
// Env: S02_ALIVE_SECS (default 30) minimum lifetime, S02_TIMEOUT_SECS (default 60) overall wait.
import { spawn, spawnSync } from "node:child_process";
import { existsSync, mkdirSync, rmSync, statSync } from "node:fs";
import { homedir } from "node:os";
import { join, relative, resolve } from "node:path";
import { findApp, walk, win } from "./s02-install-smoke.mjs";

const [installArg, dataArg] = process.argv.slice(2);
if (!installArg || !dataArg) {
  console.error("usage: node s02-first-run-smoke.mjs <install dir> <data dir>");
  process.exit(2);
}
const install = resolve(installArg);
const data = resolve(dataArg);
const aliveSecs = Number(process.env.S02_ALIVE_SECS ?? 30);
const timeoutSecs = Number(process.env.S02_TIMEOUT_SECS ?? 60);
const fail = (msg) => {
  console.error(`FAIL: ${msg}`);
  process.exit(1);
};
const list = (dir) => (existsSync(dir) ? walk(dir).map((p) => relative(dir, p).split("\\").join("/")).sort() : []);

if (!existsSync(install) || !statSync(install).isDirectory()) fail(`install dir not found: ${install}`);
let found;
try {
  found = findApp(install);
} catch (e) {
  fail(e.message);
}
const name = found.apps.find((n) => /^doki(\.exe)?$/i.test(n)) ?? found.apps[0];
const exe = join(found.appDir, name);

// The per-user data dir the app would use without DOKI_USER_DATA (identifier from tauri.conf.json).
const realDir = process.platform === "darwin"
  ? join(homedir(), "Library", "Application Support", "io.lemoncloud.doki")
  : win && process.env.APPDATA
    ? join(process.env.APPDATA, "io.lemoncloud.doki")
    : undefined;
const realExisted = realDir ? existsSync(realDir) : true;

rmSync(data, { recursive: true, force: true });
mkdirSync(data, { recursive: true });
const installBefore = list(install);

const child = spawn(exe, [], {
  stdio: ["ignore", "ignore", "pipe"],
  env: { ...process.env, DOKI_USER_DATA: data },
  detached: !win, // own process group on unix so the kill reaches helper processes
});
let stderr = "";
child.stderr.on("data", (d) => (stderr += d));
let exitCode;
let exitSignal;
child.on("exit", (code, signal) => ((exitCode = code), (exitSignal = signal)));
child.on("error", (e) => fail(`could not start ${exe}: ${e.message}`));

const stop = async () => {
  if (exitCode !== undefined || exitSignal) return;
  if (win) spawnSync("taskkill", ["/PID", String(child.pid), "/T", "/F"]);
  else process.kill(-child.pid, "SIGTERM");
  for (let i = 0; i < 20 && exitCode === undefined && !exitSignal; i++) await new Promise((r) => setTimeout(r, 250));
  if (!win && exitCode === undefined && !exitSignal) process.kill(-child.pid, "SIGKILL");
};
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

// logs/main.log is written by install_logger() in the setup hook, before the window is built.
const required = ["logs/main.log"];
const optional = ["settings.json", `mcp/${win ? "doki-mcp.exe" : "doki-mcp"}`];
const started = Date.now();
let aliveOk = false;
let missing = required;
while ((Date.now() - started) / 1000 < timeoutSecs) {
  await sleep(500);
  if (exitCode !== undefined || exitSignal) {
    const tail = stderr.trim().split("\n").slice(-40).join("\n");
    fail(`app exited early after ${Math.round((Date.now() - started) / 1000)}s (code ${exitCode}, signal ${exitSignal})\n--- stderr (last 40 lines) ---\n${tail}`);
  }
  aliveOk = (Date.now() - started) / 1000 >= aliveSecs;
  missing = required.filter((f) => !existsSync(join(data, f)));
  if (aliveOk && missing.length === 0) break;
}
const finalFiles = list(data);
const tail = stderr.trim().split("\n").slice(-40).join("\n");
await stop();
if (!aliveOk) fail(`app was not alive for ${aliveSecs}s within ${timeoutSecs}s`);
if (missing.length) fail(`first-run files missing in data dir: ${missing.join(",")}\n--- stderr (last 40 lines) ---\n${tail}`);
console.log(`app started: ok (alive ${aliveSecs}s)`);

const made = finalFiles.filter((f) => required.includes(f) || optional.includes(f));
console.log(`first-run data: ${made.join(", ")}${optional.filter((f) => !finalFiles.includes(f)).length ? " (absent optional: " + optional.filter((f) => !finalFiles.includes(f)).join(", ") + ")" : ""}`);

const added = list(install).filter((p) => !installBefore.includes(p));
if (added.length) fail(`app wrote into the install dir: ${added.join(",")}`);
console.log("install dir unchanged: ok");

if (realExisted) console.log("real user data dir untouched: skipped (existed before or unknown platform)");
else if (existsSync(realDir)) fail(`DOKI_USER_DATA leaked: ${realDir} was created (${list(realDir).join(",")})`);
else console.log("real user data dir untouched: ok");

console.log("data dir files:");
for (const f of list(data)) console.log(`  ${f}`);
