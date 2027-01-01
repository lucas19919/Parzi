// Visual QA snapshots of mock.html (`npm run snap -- --out <dir> [views...]`).
// Uses PARZI_UI_URL if set, otherwise starts and stops a temporary Vite server.
import { spawn } from "node:child_process";
import { mkdir } from "node:fs/promises";
import { createServer } from "node:net";
import { tmpdir } from "node:os";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { launchBrowser } from "./browser.mjs";

const UI_DIR = resolve(dirname(fileURLToPath(import.meta.url)), "..");
const args = process.argv.slice(2);
let outDir = join(tmpdir(), "parzi-snap");
const requested = [];
for (let i = 0; i < args.length; i++) {
  if (args[i] === "--out" && args[i + 1]) {
    outDir = resolve(args[++i]);
  } else if (!args[i].startsWith("-")) {
    requested.push(args[i]);
  }
}

const SHOTS = {
  home: {
    query: "view=home&bg=1",
    async prepare(page) {
      await page.waitForTimeout(300);
    },
  },
  session: {
    query: "view=session",
    async prepare(page) {
      await page.waitForTimeout(300);
    },
  },
  plan: {
    query: "view=session",
    async prepare(page) {
      // Open the dedicated Plan view in the side pane when available.
      const planBtn = page.locator('.pane .info-row, .pane button, .stage-card button').filter({ hasText: /^Plan$/ }).first();
      if (await planBtn.isVisible().catch(() => false)) {
        await planBtn.click();
      } else {
        await page.locator(".pane-strip .add").click().catch(() => {});
        await page.waitForTimeout(200);
        await page.locator(".pane .launch button").filter({ hasText: "Plan" }).first().click().catch(() => {});
      }
      await page.waitForTimeout(350);
    },
  },
  picker: {
    query: "view=session",
    async prepare(page) {
      await page.locator(".ob .model").first().click();
      await page.waitForSelector(".picker", { timeout: 5000 });
      const row = page.locator(".picker .row").first();
      if (await row.isVisible().catch(() => false)) {
        await row.hover();
      }
      await page.waitForTimeout(300);
    },
  },
  files: {
    query: "view=home",
    async prepare(page) {
      await page.locator(".home-launch button").filter({ hasText: "Files" }).first().click();
      await page.waitForTimeout(400);
    },
  },
  manager: {
    query: "view=manager",
    async prepare(page) {
      await page.waitForTimeout(350);
    },
  },
};

const names = requested.length ? requested : Object.keys(SHOTS);
for (const name of names) {
  if (!SHOTS[name]) {
    console.error(`Unknown snapshot "${name}". Available: ${Object.keys(SHOTS).join(", ")}`);
    process.exit(2);
  }
}

function freePort() {
  return new Promise((resolvePort, reject) => {
    const srv = createServer();
    srv.unref();
    srv.on("error", reject);
    srv.listen(0, "127.0.0.1", () => {
      const addr = srv.address();
      const port = typeof addr === "object" && addr ? addr.port : 1429;
      srv.close(() => resolvePort(port));
    });
  });
}

async function waitForUrl(url, ms = 15000) {
  const deadline = Date.now() + ms;
  while (Date.now() < deadline) {
    try {
      const res = await fetch(url);
      if (res.ok) return;
    } catch {}
    await new Promise((r) => setTimeout(r, 150));
  }
  throw new Error(`Timed out waiting for ${url}`);
}

async function startVite() {
  const port = await freePort();
  const viteBin = join(UI_DIR, "node_modules", "vite", "bin", "vite.js");
  const child = spawn(process.execPath, [viteBin, "--host", "127.0.0.1", "--port", String(port), "--strictPort"], {
    cwd: UI_DIR,
    stdio: ["ignore", "pipe", "pipe"],
  });
  let logs = "";
  child.stdout.on("data", (d) => (logs = (logs + d).slice(-4000)));
  child.stderr.on("data", (d) => (logs = (logs + d).slice(-4000)));
  const url = `http://127.0.0.1:${port}/mock.html`;
  try {
    await waitForUrl(url, 15000);
  } catch (err) {
    child.kill();
    throw new Error(`${err.message}\n${logs}`);
  }
  return {
    url,
    stop() {
      if (!child.killed) child.kill();
    },
  };
}

await mkdir(outDir, { recursive: true });
const server = process.env.PARZI_UI_URL ? null : await startVite();
const baseUrl = process.env.PARZI_UI_URL ?? server.url;
const browser = await launchBrowser();
const errors = [];

try {
  const context = await browser.newContext({ viewport: { width: 1280, height: 800 }, deviceScaleFactor: 1 });
  const page = await context.newPage();
  for (const name of names) {
    const shotErrors = [];
    const onPageError = (e) => shotErrors.push(`pageerror: ${e.message}`);
    const onConsole = (msg) => {
      if (msg.type() !== "error") return;
      const loc = msg.location()?.url ?? "";
      if (loc.startsWith("http://asset.localhost/")) return;
      shotErrors.push(`console.error: ${msg.text()}`);
    };
    page.on("pageerror", onPageError);
    page.on("console", onConsole);
    try {
      await page.goto(`${baseUrl}?${SHOTS[name].query}`, { waitUntil: "load", timeout: 15000 });
      await page.waitForSelector("html[data-app-ready]", { timeout: 15000 });
      await SHOTS[name].prepare(page);
      const file = join(outDir, `${name}.png`);
      await page.screenshot({ path: file });
      console.log(`${name}: ${file}`);
      for (const e of shotErrors) errors.push(`${name}: ${e}`);
    } finally {
      page.off("pageerror", onPageError);
      page.off("console", onConsole);
    }
  }
  await context.close();
} finally {
  await browser.close();
  server?.stop();
}

if (errors.length) {
  console.error("\nSnapshot errors:");
  for (const e of errors) console.error(`  ${e}`);
  process.exit(1);
}
