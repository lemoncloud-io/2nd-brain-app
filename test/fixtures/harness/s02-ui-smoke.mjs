// S02 step 4 smoke: drive the installed Doki app's own window without a human and keep a screenshot per step.
// Windows: WebView2 opens the Chrome DevTools Protocol when WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS carries
// --remote-debugging-port; the script talks CDP with node's own fetch + WebSocket (no dependencies) and goes
// first-run screen -> create my vault -> vault opened (screen and disk) -> a document rendered -> wikify (optional).
// macOS: WKWebView has no CDP/WebDriver, so it only checks that the app has a window and takes a screen capture.
// Usage: node s02-ui-smoke.mjs <install dir> <data dir> <screenshot dir>. ui-hangul-ignore: developer comment
// Env: S02_CDP_PORT (default 9222), S02_REAL_CLAUDE=1 (use the claude on PATH instead of the fake engine and chat too).
//
// Facts this relies on (doki-app sources, same at tag v0.2.5):
//   - First run is an overlay with one step at a time: purpose -> engine -> github -> vault
//     (src/renderer/src/views/start-view.tsx, src/renderer/src/lib/start-steps.ts). The engine step only
//     passes when `claude --version` and `claude auth status` say installed + logged in, so the fake engine
//     (fake-engine.mjs via a claude.cmd on PATH) is put first on PATH (crates/doki-cli/src/resolve.rs).
//   - "Create my vault" without GitHub makes a local skeleton in DOKI_VAULT_PARENT (else Documents)
//     (src-tauri/src/lib.rs VAULT_PARENT_ENV, src-tauri/src/commands/vault.rs vault_create_starter).
import { spawn, spawnSync } from "node:child_process";
import { cpSync, existsSync, mkdirSync, mkdtempSync, readFileSync, readdirSync, realpathSync, rmSync, statSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { basename, dirname, join, relative, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { findApp, walk, win } from "./s02-install-smoke.mjs";

const [installArg, dataArg, shotsArg] = process.argv.slice(2);
if (!installArg || !dataArg || !shotsArg) {
  console.error("usage: node s02-ui-smoke.mjs <install dir> <data dir> <screenshot dir>");
  process.exit(2);
}
const install = resolve(installArg);
const data = resolve(dataArg);
const shots = resolve(shotsArg);
const port = Number(process.env.S02_CDP_PORT ?? 9222);
const realClaude = process.env.S02_REAL_CLAUDE === "1";
const here = dirname(fileURLToPath(import.meta.url));
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const list = (dir) => (existsSync(dir) ? walk(dir).map((p) => relative(dir, p).split("\\").join("/")).sort() : []);
// realpath: on Windows tmpdir() can be an 8.3 short path (RUNNER~1); a real user's Documents path is a long one.
const scratch = mkdtempSync(join(realpathSync.native(tmpdir()), "s02-ui-"));
const vaultParent = join(scratch, "vaults"); // the only place a vault is created; removed at the end
const fakeBin = join(scratch, "bin");
const POLICY_KEY = "HKLM\\Software\\Policies\\Microsoft\\Edge\\WebView2\\AdditionalBrowserArguments";
// Remove the policy value this script set (runner-local; nothing else uses it).
const dropPolicy = () => win && spawnSync("reg", ["delete", POLICY_KEY, "/f"], { encoding: "utf8" });

let child;
let exitCode;
let exitSignal;
let page; // CDP session

const kill = () => {
  if (!child || exitCode !== undefined || exitSignal) return;
  if (win) spawnSync("taskkill", ["/PID", String(child.pid), "/T", "/F"]);
  else process.kill(-child.pid, "SIGKILL");
};
const stop = async () => {
  if (!child || exitCode !== undefined || exitSignal) return;
  if (win) spawnSync("taskkill", ["/PID", String(child.pid), "/T", "/F"]);
  else process.kill(-child.pid, "SIGTERM");
  for (let i = 0; i < 20 && exitCode === undefined && !exitSignal; i++) await sleep(250);
  kill();
};
const logTail = () => {
  const f = join(data, "logs", "main.log"); // lines are redacted before they are written (doki-diagnostics log.rs)
  return existsSync(f) ? readFileSync(f, "utf8").trimEnd().split("\n").slice(-40).join("\n") : "(no logs/main.log)";
};
const fail = async (msg) => {
  console.error(`FAIL: ${msg}`);
  if (page) {
    try {
      await shot("fail.png");
      console.error(`--- visible text (first 300 chars) ---\n${(await evaluate("document.body.innerText")).slice(0, 300)}`);
    } catch (e) {
      console.error(`(no failure screenshot: ${e.message})`);
    }
  }
  console.error(`--- logs/main.log (last 40 lines) ---\n${logTail()}`);
  page?.ws.close();
  kill();
  dropPolicy();
  rmSync(scratch, { recursive: true, force: true });
  process.exit(1);
};

// --- minimal CDP client --------------------------------------------------------------------------------
const connect = async () => {
  const targets = await (await fetch(`http://127.0.0.1:${port}/json/list`)).json();
  const target = targets.find((t) => t.type === "page" && t.webSocketDebuggerUrl);
  if (!target) throw new Error(`no page target among ${targets.length}`);
  const ws = new WebSocket(target.webSocketDebuggerUrl);
  await new Promise((ok, ko) => ((ws.onopen = ok), (ws.onerror = () => ko(new Error("websocket error")))));
  const pending = new Map();
  let next = 1;
  ws.onmessage = (m) => {
    const msg = JSON.parse(m.data);
    pending.get(msg.id)?.(msg);
  };
  const send = (method, params = {}) =>
    new Promise((ok, ko) => {
      const id = next++;
      const timer = setTimeout(() => ko(new Error(`${method}: no answer within 20s`)), 20000);
      pending.set(id, (msg) => (clearTimeout(timer), pending.delete(id), msg.error ? ko(new Error(`${method}: ${msg.error.message}`)) : ok(msg.result)));
      ws.send(JSON.stringify({ id, method, params }));
    });
  return { ws, send, url: target.url };
};
const evaluate = async (expression) => {
  const r = await page.send("Runtime.evaluate", { expression, returnByValue: true, awaitPromise: true });
  if (r.exceptionDetails) throw new Error(`evaluate: ${r.exceptionDetails.exception?.description ?? r.exceptionDetails.text}`);
  return r.result.value;
};
const shot = async (name) => {
  const { data: png } = await page.send("Page.captureScreenshot", { format: "png" });
  writeFileSync(join(shots, name), Buffer.from(png, "base64"));
};
// soft: throw instead of failing the run (optional steps).
const waitFor = async (expression, secs, what, soft = false) => {
  const until = Date.now() + secs * 1000;
  const stopWith = (msg) => (soft ? Promise.reject(new Error(msg)) : fail(msg));
  for (;;) {
    if (exitCode !== undefined || exitSignal) await stopWith(`app exited (code ${exitCode}, signal ${exitSignal}) while waiting for ${what}`);
    const v = await evaluate(expression).catch(() => undefined);
    if (v) return v;
    if (Date.now() > until) await stopWith(`timed out after ${secs}s waiting for ${what}`);
    await sleep(500);
  }
};
const sel = (id) => `document.querySelector('[data-testid="${id}"]')`;
// Click a data-testid element once it exists and is enabled.
const click = (id, secs = 30, soft = false) =>
  waitFor(`(() => { const e = ${sel(id)}; if (!e || e.disabled) return false; e.click(); return true })()`, secs, `[data-testid=${id}] to click`, soft);
const step = () => evaluate(`${sel("onboarding-step")}?.getAttribute("data-step") ?? null`);
const visibleText = () => evaluate("document.body.innerText");

// --- launch ----------------------------------------------------------------------------------------------
if (!existsSync(install) || !statSync(install).isDirectory()) await fail(`install dir not found: ${install}`);
let found;
try {
  found = findApp(install);
} catch (e) {
  await fail(e.message);
}
const exe = join(found.appDir, found.apps.find((n) => /^doki(\.exe)?$/i.test(n)) ?? found.apps[0]);
rmSync(data, { recursive: true, force: true });
mkdirSync(data, { recursive: true });
mkdirSync(shots, { recursive: true });
mkdirSync(vaultParent, { recursive: true });
const installBefore = list(install);

// Real Claude: the cheapest model, chosen the way the settings screen stores it (crates/doki-settings engine_settings).
if (realClaude) writeFileSync(join(data, "settings.json"), JSON.stringify({ engine: "claude", model: "haiku" }));
const env = { ...process.env, DOKI_USER_DATA: data, DOKI_VAULT_PARENT: vaultParent };
delete env.GH_TOKEN; // the runner's token is not the user's GitHub login
delete env.GITHUB_TOKEN;
if (win) env.WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS = `--remote-debugging-port=${port}`;
if (win && !realClaude) {
  // Fake engine first on PATH as claude.cmd: answers --version, auth status and the wikify draft run.
  mkdirSync(fakeBin);
  cpSync(join(here, "e2e-claude.cmd"), join(fakeBin, "claude.cmd"));
  cpSync(join(here, "fake-engine.mjs"), join(fakeBin, "fake-engine.mjs"));
  const pathKey = Object.keys(env).find((k) => k.toUpperCase() === "PATH") ?? "PATH";
  env[pathKey] = `${fakeBin};${env[pathKey] ?? ""}`;
}
if (win) {
  // WebView2 keeps its browser profile in the per-user app dir even with DOKI_USER_DATA, so a browser process left
  // by an earlier step would be reused and the new switches ignored. Stop stray ones first.
  const tk = spawnSync("taskkill", ["/F", "/IM", "msedgewebview2.exe"], { encoding: "utf8" });
  console.log(`stray webview2 processes before launch: ${tk.status === 0 ? "found and stopped" : "none"}`);
  // The env var does not reach the browser here: wry always passes its own additionalBrowserArguments, and on an
  // elevated host (GitHub's Windows runner) with WebView2 Runtime 150+ the env var and the HKCU policy are ignored
  // (tauri-apps/wry#1782, #1805; seen in CI runs 2-4). The HKLM per-app policy (value name = exe name) is honoured.
  const reg = spawnSync("reg", ["add", POLICY_KEY, "/v", basename(exe), "/t", "REG_SZ", "/d", `--remote-debugging-port=${port}`, "/f"], { encoding: "utf8" });
  console.log(`webview2 policy for ${basename(exe)}: ${reg.status === 0 ? "set" : `not set (${(reg.stderr || "").trim()})`}`);
}
child = spawn(exe, [], { stdio: ["ignore", "ignore", "ignore"], env, detached: !win });
child.on("exit", (code, signal) => ((exitCode = code), (exitSignal = signal)));
child.on("error", (e) => fail(`could not start ${exe}: ${e.message}`));

// --- macOS: window check only ----------------------------------------------------------------------------
if (!win) {
  await sleep(15000);
  if (exitCode !== undefined || exitSignal) await fail(`app exited early (code ${exitCode}, signal ${exitSignal})`);
  const osa = spawnSync("osascript", ["-e", `tell application "System Events" to get name of every window of (first process whose unix id is ${child.pid})`], { encoding: "utf8", timeout: 20000 });
  if (osa.status === 0) {
    const names = osa.stdout.trim();
    if (!names) await fail("System Events sees the app process but no window");
    console.log(`window rendered: ok (System Events windows: ${names})`);
  } else console.log(`window rendered: skipped (osascript System Events failed: ${(osa.stderr || osa.error?.message || "").trim().split("\n")[0]})`);
  const cap = spawnSync("screencapture", ["-x", join(shots, "01-first-run-macos.png")], { encoding: "utf8", timeout: 20000 });
  if (cap.status === 0 && existsSync(join(shots, "01-first-run-macos.png"))) console.log("screen capture: ok (01-first-run-macos.png)");
  else console.log(`screen capture: skipped (screencapture exit ${cap.status}: ${(cap.stderr || "").trim().split("\n")[0]})`);
  console.log("UI automation: skipped (WKWebView has no CDP/WebDriver on macOS)");
  await stop();
  const added = list(install).filter((p) => !installBefore.includes(p));
  if (added.length) await fail(`app wrote into the install dir: ${added.join(",")}`);
  console.log("install dir unchanged: ok");
  rmSync(scratch, { recursive: true, force: true });
  process.exit(0);
}

// --- Windows: CDP ----------------------------------------------------------------------------------------
{
  const until = Date.now() + 60000;
  let last = "";
  while (!page) {
    if (exitCode !== undefined || exitSignal) await fail(`app exited early (code ${exitCode}, signal ${exitSignal})`);
    try {
      page = await connect();
    } catch (e) {
      last = e.message;
      if (Date.now() > until) {
        // Which WebView2 processes run with which switches, and what listens: tells whether the env var reached them.
        const ps = spawnSync("powershell", ["-NoProfile", "-Command", "Get-CimInstance Win32_Process -Filter \"Name='msedgewebview2.exe'\" | Select-Object -First 3 -ExpandProperty CommandLine; Get-NetTCPConnection -State Listen | Where-Object LocalPort -gt 9000 | Select-Object LocalAddress,LocalPort,OwningProcess | Format-Table -AutoSize | Out-String"], { encoding: "utf8", timeout: 30000 });
        console.error(`--- msedgewebview2 command lines (first 3) and listeners > 9000 ---\n${(ps.stdout || ps.stderr || "").replace(/--[a-z-]*token[^ ]*/gi, "").slice(0, 3000)}`);
        await fail(`no CDP endpoint on 127.0.0.1:${port} within 60s (${last}); WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS did not open remote debugging`);
      }
      await sleep(1000);
    }
  }
}
// Rendered = something visible and either the first-run overlay or the shell is in the DOM.
await waitFor(`document.body && [...document.body.querySelectorAll("*")].some((e) => e.getClientRects().length) && !!(${sel("onboarding")} || ${sel("chat-pane")})`, 60, "the first screen to render");
await shot("01-first-run.png");
const buttons = await evaluate(`[...document.querySelectorAll("button")].filter((e) => e.getClientRects().length).length`);
console.log(`window rendered: ok (${await evaluate("document.title")}, ${buttons} visible buttons, ${await evaluate("location.href")})`);

// First-run steps. Each step may already be done (e.g. engine ok), so follow data-step.
await waitFor(`!!${sel("onboarding-step")}`, 30, "the onboarding step");
await click("purpose-skip");
await waitFor(`${sel("onboarding-step")}?.getAttribute("data-step") !== "purpose"`, 30, "leaving the purpose step");
await sleep(1000);
await shot("02-after-purpose.png");
if ((await step()) === "engine") {
  // Give the engine check time (it runs claude --version and auth status).
  const until = Date.now() + 30000;
  while ((await step()) === "engine" && Date.now() < until) await sleep(500);
  if ((await step()) === "engine") {
    const state = await evaluate(`${sel("engine-connect")}?.getAttribute("data-state") ?? "(none)"`);
    await fail(`engine step did not pass (engine-connect data-state=${state}); the app did not accept the claude on PATH`);
  }
}
if ((await step()) === "github") {
  await click("github-later");
  await waitFor(`${sel("onboarding-step")}?.getAttribute("data-step") !== "github"`, 30, "leaving the github step");
}
await waitFor(`${sel("onboarding-step")}?.getAttribute("data-step") === "vault"`, 30, "the vault step");
await shot("03-vault-step.png");
await click("vault-starter-create");
await waitFor(`!${sel("onboarding")} || !!${sel("start-complete")}`, 90, "the vault to be created (onboarding closed or start-complete)");
await sleep(2000);
// A first-run tour dialog may open after setup; close it so the shell is reachable.
await evaluate(`${sel("tour-skip")}?.click(), true`);
await sleep(500);
await shot("04-vault-created.png");

// Disk: the vault folder made under DOKI_VAULT_PARENT, with every required entry (crates/doki-vault/src/open.rs).
const made = readdirSync(vaultParent).map((n) => join(vaultParent, n)).filter((p) => existsSync(join(p, "VAULT_RULES.md")));
if (made.length !== 1) await fail(`expected one vault folder in DOKI_VAULT_PARENT, found ${made.length}: ${readdirSync(vaultParent).join(",")}`);
const vault = made[0];
const required = ["VAULT_RULES.md", "wiki", "wiki/INDEX.md", "raw", "Clippings", "templates"];
const missing = required.filter((r) => !existsSync(join(vault, r)));
if (missing.length) await fail(`created vault lacks ${missing.join(",")}`);
const docsOnDisk = list(vault).filter((p) => p.endsWith(".md") && !p.startsWith(".git/"));
// Screen: the file tree shows the vault.
await waitFor(`!!document.querySelector('[data-testid^="tree-"]')`, 30, "the file tree");
const treeItems = await evaluate(`document.querySelectorAll('[data-testid^="tree-"]').length`);
console.log(`vault created via UI: ok (<vault parent>/${relative(vaultParent, vault)}, ${docsOnDisk.length} md files on disk, ${treeItems} tree items on screen)`);

// Open wiki/INDEX.md from the tree and wait for the reader to show text.
const expand = async (dir) => {
  await waitFor(`!!${sel("tree-dir:" + dir)}`, 30, `tree folder ${dir}`);
  await waitFor(`(() => { const d = ${sel("tree-dir:" + dir)}; if (d.getAttribute("aria-expanded") !== "true") d.click(); return d.getAttribute("aria-expanded") === "true" })()`, 15, `tree folder ${dir} to expand`);
};
await expand("wiki");
await click("tree-file:wiki/INDEX.md");
await waitFor(`(${sel("wiki-reader")}?.innerText ?? "").trim().length > 0`, 30, "the reader to show wiki/INDEX.md");
await sleep(500);
await shot("05-document.png");
console.log(`document rendered: ok (wiki/INDEX.md, ${(await evaluate(`${sel("wiki-reader")}.innerText`)).trim().length} chars)`);

// Optional: wikify the harness clipping from the side pane, then merge the drafts in review.
const ingest = async () => {
  const before = new Set(list(join(vault, "wiki")));
  cpSync(join(here, "clipping-s01.md"), join(vault, "Clippings", "clipping-s01.md"));
  await sleep(2000);
  if (!(await evaluate(`${sel("chat-pane")}?.getClientRects().length > 0`))) await click("toggle-chat", 30, true);
  await click("chat-tab-ingest", 30, true);
  const until = Date.now() + 30000;
  while (!(await evaluate(`(() => { const e = ${sel("ingest-start")}; return !!e && !e.disabled })()`))) {
    if (Date.now() > until) return `ingest-start not enabled within 30s: ${(await visibleText()).slice(0, 120).replace(/\s+/g, " ")}`;
    await sleep(500);
  }
  await click("ingest-start", 30, true);
  const end = Date.now() + (realClaude ? 300000 : 90000);
  while (!(await evaluate(`!!${sel("ingest-outcome")}`))) {
    if (Date.now() > end) return "no ingest-outcome in time";
    await sleep(1000);
  }
  await sleep(1000);
  await shot("06-ingest.png");
  await click("nav-knowledge", 30, true);
  await click("knowledge-tab-review", 30, true);
  await click("review-finalize", 30, true);
  await click("review-confirm-merge", 30, true);
  await waitFor(`!!${sel("review-result")}`, 60, "the review result", true);
  await sleep(1000);
  await shot("07-review.png");
  const added = list(join(vault, "wiki")).filter((p) => !before.has(p) && p.endsWith(".md"));
  if (added.length === 0) return `review finished but no new wiki page on disk (${(await evaluate(`${sel("review-result")}.innerText`)).slice(0, 120)})`;
  return { added };
};
const result = await ingest().catch((e) => `error: ${e.message}`);
if (typeof result === "string" && realClaude) await fail(`ingest via UI (real claude): ${result}`);
if (typeof result === "string") console.log(`ingest via UI: skipped (${result})`);
else console.log(`ingest via UI: ok (${realClaude ? "real claude" : "fake engine"}, ${result.added.length} new wiki pages: ${result.added.join(",")})`);

// Real Claude only: ask in the chat pane about a fact that exists only in this vault (the clipping's one line).
if (realClaude) {
  const chat = async () => {
    const started = Date.now();
    await click("chat-tab-chat", 30, true);
    const question = "In this vault, what does the clipping titled Back Pressure say queues do? Answer in one short sentence.";
    await waitFor(`(() => { const e = ${sel("chat-input")}; if (!e) return false; Object.getOwnPropertyDescriptor(HTMLTextAreaElement.prototype, "value").set.call(e, ${JSON.stringify(question)}); e.dispatchEvent(new Event("input", { bubbles: true })); return true })()`, 30, "the chat input", true);
    await click("chat-ask", 30, true);
    const answer = `[...document.querySelectorAll('[data-testid="chat-message-assistant"]')].map((e) => e.innerText).join(" ")`;
    // A user answers permission cards by hand; click "allow" and report how many came and what they asked.
    const cards = [];
    const until = Date.now() + 240000;
    while (!(await evaluate(`/push(es|ing)?\\s+back/i.test(${answer})`))) {
      if (Date.now() > until) throw new Error(`timed out after 240s waiting for an answer that says queues push back (permission cards: ${cards.length})`);
      const card = await evaluate(`(() => { const b = ${sel("chat-permission-allow")}; if (!b) return null; const t = ${sel("chat-permission-card")}?.innerText ?? ""; b.click(); return t })()`);
      if (card !== null) cards.push(card.replace(/\s+/g, " ").slice(0, 160));
      await sleep(1000);
    }
    if (cards.length) console.log(`chat permission cards allowed: ${cards.length} (first: ${cards[0]})`);
    await sleep(1000);
    await shot("08-chat.png");
    return Math.round((Date.now() - started) / 1000);
  };
  const secs = await chat().catch(async (e) => `${e.message}; last answer: ${(await evaluate(`[...document.querySelectorAll('[data-testid="chat-message-assistant"]')].map((e) => e.innerText).join(" ")`).catch(() => "")).slice(0, 200).replace(/\s+/g, " ")}`);
  if (typeof secs === "number") console.log(`chat via UI: ok (${secs}s)`);
  else {
    await shot("08-chat-fail.png").catch(() => {});
    await fail(`chat via UI: ${secs}`);
  }
}

page.ws.close();
await stop();
dropPolicy();
const added = list(install).filter((p) => !installBefore.includes(p));
if (added.length) await fail(`app wrote into the install dir: ${added.join(",")}`);
console.log("install dir unchanged: ok");
rmSync(scratch, { recursive: true, force: true });
