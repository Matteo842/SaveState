// Looks for cut, covered or hard to read texts in every window of the page,
// in all languages and all themes. It builds the preview (the page with its
// fake service) in a temporary folder and drives it in a Chrome without a
// window, at the smallest size of SaveState (720 x 600). Nothing is
// installed: Node talks to Chrome itself.
//
//   pnpm cut-texts                        everything (a minute or two)
//   pnpm cut-texts --lang de,ru --theme dark --only cloud
//   pnpm cut-texts --shots <folder>       also a picture of every window
//
// Ends with code 1 when something is wrong. The windows are the list SCENES
// in cut-texts-scenes.mjs: a new dialog needs a line there. CHROME = the
// path of another Chrome or Edge.

import { spawn } from "node:child_process";
import { existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { createServer } from "node:http";
import { tmpdir } from "node:os";
import { extname, join } from "node:path";
import { setTimeout as wait } from "node:timers/promises";
import { fileURLToPath } from "node:url";
import { build } from "vite";
import { SCENES, helpers, scan } from "./cut-texts-scenes.mjs";

const LANGUAGES = ["en", "it", "de", "fr", "es", "pt", "ru", "ja", "zh_CN"];
const PAGES = 8;
/** A window that does not come up in this time is a mistake in its scene. */
const LONGEST_MS = 15_000;
const option = (name) => {
  const at = process.argv.indexOf(`--${name}`);
  return at < 0 ? null : (process.argv[at + 1] ?? "");
};
const languages = option("lang")?.split(",") ?? LANGUAGES;
const themes = option("theme")?.split(",") ?? ["dark", "light", "oled"];
const only = option("only");
const shots = option("shots");
const scenes = SCENES.filter((scene) => !only || only.split(",").some((part) => scene.name.includes(part)));

const chrome = [
  process.env.CHROME,
  "C:/Program Files/Google/Chrome/Application/chrome.exe",
  "C:/Program Files (x86)/Microsoft/Edge/Application/msedge.exe",
  "/usr/bin/google-chrome",
  "/usr/bin/chromium",
].find((path) => path && existsSync(path));
if (!chrome) throw new Error("No Chrome found: set CHROME to its path");
if (shots) mkdirSync(shots, { recursive: true });

// ---- The preview, as files: the development server is much slower ----------
const folder = mkdtempSync(join(tmpdir(), "savestate-cut-texts-"));
const page = join(folder, "page");
await build({
  configFile: fileURLToPath(new URL("../vite.config.ts", import.meta.url)),
  logLevel: "error",
  build: { outDir: page, minify: false, reportCompressedSize: false },
});
const TYPES = { ".html": "text/html", ".js": "text/javascript", ".css": "text/css", ".svg": "image/svg+xml", ".png": "image/png" };
const server = createServer((request, response) => {
  const { pathname } = new URL(request.url, "http://localhost");
  const file = join(page, pathname === "/" ? "index.html" : pathname);
  if (!file.startsWith(page) || !existsSync(file)) return response.writeHead(404).end();
  return response.writeHead(200, { "Content-Type": TYPES[extname(file)] ?? "application/octet-stream", "Cache-Control": "max-age=600" }).end(readFileSync(file));
});
await new Promise((resolve) => server.listen(0, "127.0.0.1", resolve));
const address = `http://127.0.0.1:${server.address().port}`;

// ---- Chrome -----------------------------------------------------------------
const profile = join(folder, "chrome");
// Several windows at once, and none of them may slow down behind the others.
const AWAKE = ["--disable-background-timer-throttling", "--disable-renderer-backgrounding", "--disable-backgrounding-occluded-windows"];
const browser = spawn(
  chrome,
  ["--headless=new", "--remote-debugging-port=0", `--user-data-dir=${profile}`, "--no-first-run", "--disable-extensions", ...AWAKE, "about:blank"],
  { stdio: "ignore" },
);
const portFile = join(profile, "DevToolsActivePort");
for (let tries = 0; !existsSync(portFile) && tries < 100; tries += 1) await wait(100);
await wait(100);
const [port, path] = readFileSync(portFile, "utf8").trim().split("\n");
const socket = new WebSocket(`ws://127.0.0.1:${port}${path}`);
await new Promise((resolve, reject) => {
  socket.onopen = resolve;
  socket.onerror = reject;
});
const answers = new Map();
let calls = 0;
socket.onmessage = ({ data }) => {
  const message = JSON.parse(data);
  const answer = answers.get(message.id);
  if (!answer) return;
  answers.delete(message.id);
  if (message.error) answer.reject(new Error(message.error.message));
  else answer.resolve(message.result);
};
const send = (method, params = {}, sessionId) =>
  new Promise((resolve, reject) => {
    calls += 1;
    answers.set(calls, { resolve, reject });
    socket.send(JSON.stringify({ id: calls, method, params, sessionId }));
  });

// ---- The windows --------------------------------------------------------------
const jobs = scenes.flatMap((scene) => languages.map((lang) => ({ scene, lang })));
/** "kind | element | text" -> where it was seen. */
const found = new Map();
const broken = [];

async function look(call, { scene, lang }) {
  const query = new URLSearchParams(`${scene.query ?? ""}&lang=${lang}&theme=${themes[0]}`);
  await call("Page.navigate", { url: `${address}/?${query}` });
  const run = async (code) => {
    const { result, exceptionDetails } = await call("Runtime.evaluate", { expression: code, awaitPromise: true, returnByValue: true });
    if (exceptionDetails) throw new Error(exceptionDetails.exception?.description?.split("\n")[0] ?? exceptionDetails.text);
    return result.value;
  };
  await run(`new Promise((done) => { const look = () => location.search.includes("lang=${lang}") && document.querySelector("#root > *") ? done() : setTimeout(look, 20); look(); })`);
  await run(`(async () => { const h = (${helpers})(); await (${scene.steps ?? (() => {})})(h); await h.sleep(${scene.settle ?? 120}); })()`);
  // A theme changes only colors and icons: the same window, looked at once for each.
  for (const theme of scene.hard ? ["hard"] : themes) {
    if (!scene.hard) await run(`window.showTheme("${theme}")`);
    if (shots) {
      // The light of the selected row comes up in 180 ms.
      await wait(200);
      const { data } = await call("Page.captureScreenshot", { format: "png" });
      writeFileSync(join(shots, `${scene.name}-${lang}-${theme}.png`), Buffer.from(data, "base64"));
    }
    for (const { kind, element, text, detail } of await run(`(${scan})(${Boolean(scene.hard)})`)) {
      const key = `${kind} | ${element} | ${text}`;
      if (!found.has(key)) found.set(key, { detail, seen: [] });
      found.get(key).seen.push(`${scene.name}/${lang}/${theme}`);
    }
  }
}

async function worker() {
  const { targetId } = await send("Target.createTarget", { url: "about:blank", newWindow: true });
  const { sessionId } = await send("Target.attachToTarget", { targetId, flatten: true });
  const call = (method, params) => send(method, params, sessionId);
  await call("Page.enable");
  await call("Emulation.setFocusEmulationEnabled", { enabled: true });
  await call("Emulation.setDeviceMetricsOverride", { width: 720, height: 600, deviceScaleFactor: 1, mobile: false });
  for (let job = jobs.shift(); job; job = jobs.shift()) {
    const name = `${job.scene.name}/${job.lang}`;
    try {
      const late = wait(LONGEST_MS, null, { ref: false }).then(() => Promise.reject(new Error("too long")));
      await Promise.race([look(call, job), late]);
    } catch (error) {
      broken.push(`${name}: ${error.message}`);
    }
  }
}

const total = jobs.reduce((sum, { scene }) => sum + (scene.hard ? 1 : themes.length), 0);
const began = Date.now();
try {
  await Promise.all(Array.from({ length: PAGES }, worker));
} finally {
  await send("Browser.close").catch(() => {});
  await wait(500);
  if (browser.exitCode === null) browser.kill();
  server.close();
  rmSync(folder, { recursive: true, force: true, maxRetries: 10, retryDelay: 200 });
}

for (const [key, { detail, seen }] of [...found].sort()) {
  console.log(`${key}\n    ${detail} - ${seen.length} times: ${seen.slice(0, 3).join(", ")}`);
}
for (const line of broken) console.log(`NOT LOOKED AT  ${line}`);
console.log(`${total} windows in ${Math.round((Date.now() - began) / 1000)} s: ${found.size} problems, ${broken.length} not looked at`);
process.exitCode = found.size || broken.length ? 1 : 0;
