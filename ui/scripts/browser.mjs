// Shared Playwright Chromium launcher with Edge/Chrome fallback when the bundled shell is absent.
import { execSync } from "node:child_process";
import { pathToFileURL } from "node:url";
import { join } from "node:path";

async function loadPlaywright() {
  try {
    return await import(process.env.PLAYWRIGHT ?? "playwright");
  } catch {
    const root = execSync("npm root -g").toString().trim();
    return import(pathToFileURL(join(root, "playwright", "index.mjs")).href);
  }
}

export async function launchBrowser() {
  const { chromium } = await loadPlaywright();
  try {
    return await chromium.launch();
  } catch {
    for (const channel of ["msedge", "chrome"]) {
      try {
        return await chromium.launch({ channel });
      } catch {}
    }
    throw new Error("Could not launch Playwright Chromium, Microsoft Edge, or Google Chrome.");
  }
}
