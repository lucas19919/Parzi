import { readFile, writeFile } from "node:fs/promises";
import { checkInteractions, checkPage, validatePolicy } from "lintapple";
import { launchBrowser } from "./browser.mjs";

const BASE = process.env.PARZI_UI_URL ?? "http://localhost:1420/mock.html";
const VIEWS = ["home", "session", "request", "question", "approval", "manager", "settings", "setup", "page"];
const QUERY = { request: "view=session&request=file", question: "view=session&question=1", approval: "view=session&approval=1" };

const click = (name, selector, ready) => ({ name, action: "click", selector, ready: { selector: ready } });
const nth = (list, i) => `${list} > :nth-child(${i})`;
const STATES = {
  home: [
    click("project menu", ".ob .where-name", ".menu-pop"),
    { name: "project menu closed", action: "press", selector: ".ob textarea", key: "Escape", ready: { selector: ".menu-pop", state: "hidden" } },
    click("side pane", ".pane .edge", ".pane:not(.shut) .launch"),
  ],
  session: [
    { name: "viz readout", action: "hover", selector: '.viz[data-viz="line"] svg.plot', ready: { selector: ".viz-tip:not([hidden])" } },
    { name: "sessions", action: "press", selector: ".ob textarea", key: "Control+p", ready: { selector: 'input[aria-label="Find a session"]' } },
    { name: "sessions closed", action: "press", selector: 'input[aria-label="Find a session"]', key: "Escape", ready: { selector: 'input[aria-label="Find a session"]', state: "hidden" } },
    click("model picker", ".ob .model", ".picker"),
    click("permission menu", ".ob .perm-btn", ".menu-pop"),
    click("plan folded", 'section[aria-label="Plan"] .head', 'section[aria-label="Plan"] .chev.folded'),
    click("running session", ".tabs > .tab:nth-child(3) .pick", ".ob .go.stop"),
    { name: "typed ahead", action: "fill", selector: ".ob textarea", value: "Then add a test for it", ready: { selector: ".ob .go.ready" } },
    { name: "held", action: "press", selector: ".ob textarea", key: "Enter", ready: { selector: ".ob .queue-item" } },
  ],
  manager: [
    { name: "manager search", action: "fill", selector: ".page input", value: "sidebar", ready: { selector: ".page .sess .row-main" } },
    click("manager open", ".page .sess .row-main", ".stagerow .session"),
  ],
  settings: [
    // General, Projects, Providers, Connectors, Appearance.
    ...[2, 3, 4].map((i) => click(`section ${i}`, nth(".sections", i), `${nth(".sections", i)}[aria-selected="true"]`)),
    click("connector tools", ".rows .conn:last-child .row-main", ".rows .details .row:first-child"),
    click("section 5", nth(".sections", 5), `${nth(".sections", 5)}[aria-selected="true"]`),
  ],
  setup: [
    click("step 2", nth("header .page-tabs", 2), `${nth("header .page-tabs", 2)}[aria-selected="true"]`),
    click("tool notes", ".body .list > .item:first-child .more", ".list.picks"),
    click("step 3", nth("header .page-tabs", 3), `${nth("header .page-tabs", 3)}[aria-selected="true"]`),
    click("server form", ".disclose", ".remote-form"),
  ],
};

const args = process.argv.slice(2);
const jsonAt = args.indexOf("--json");
const jsonPath = jsonAt >= 0 ? args.splice(jsonAt, 2)[1] : "";
const views = args.length ? args : VIEWS;

const rawPolicy = JSON.parse(await readFile(new URL("../ui-policy.json", import.meta.url), "utf8"));
const policy = validatePolicy(rawPolicy);
const all = [];
let failed = false;

async function checkView(browser, url, interactions) {
  const timeout = 15000;
  const findings = [];
  let stateNames = [];
  for (const viewport of policy.viewports) {
    for (const colorScheme of policy.colorSchemes) {
      const context = await browser.newContext({ viewport, colorScheme, reducedMotion: "reduce", locale: "en-US", timezoneId: "UTC", deviceScaleFactor: 1 });
      try {
        const page = await context.newPage();
        page.setDefaultTimeout(timeout);
        const response = await page.goto(url, { waitUntil: "load", timeout });
        if (response && !response.ok()) throw new Error(`Page returned HTTP ${response.status()} at ${response.url()}.`);
        await page.locator("html[data-app-ready]").waitFor({ state: "visible" });
        const result = await checkPage(page, policy);
        const states = [{ name: "initial" }];
        const viewFindings = result.findings.map((f) => ({ ...f, state: "initial" }));
        if (interactions !== undefined) {
          const interaction = await checkInteractions(page, interactions, policy, { timeout });
          viewFindings.push(...interaction.findings);
          states.push(...interaction.states);
        }
        if (!stateNames.length) stateNames = states.map((s) => s.name);
        findings.push(...viewFindings.map((f) => ({ ...f, viewport, colorScheme })));
      } finally {
        await context.close();
      }
    }
  }
  return { findings, stateNames };
}

const browser = await launchBrowser();
try {
  for (const view of views) {
    const interactions = STATES[view] ? { states: STATES[view] } : undefined;
    let report;
    try {
      report = await checkView(browser, `${BASE}?${QUERY[view] ?? `view=${view}`}`, interactions);
    } catch (e) {
      failed = true;
      console.log(`${view}: check did not finish: ${e.message}`);
      continue;
    }
    for (const f of report.findings) all.push({ view, ...f });
    console.log(`${view}: ${report.findings.length} findings (${report.stateNames.join(", ")})`);
  }
} finally {
  await browser.close();
}

const byRule = new Map();
for (const f of all) {
  const key = `${f.rule}  ${f.state ?? ""}  ${f.selector}`;
  const seen = byRule.get(key) ?? { f, views: new Set(), n: 0 };
  seen.views.add(f.view);
  seen.n++;
  byRule.set(key, seen);
}
for (const [key, { f, views: v, n }] of [...byRule].sort((a, b) => a[0].localeCompare(b[0]))) {
  console.log(`\n${key}  (${n}x: ${[...v].join(", ")})\n  ${f.message}\n  Fix: ${f.fix}`);
}
if (jsonPath) await writeFile(jsonPath, JSON.stringify(all, null, 2));
console.log(`\n${all.length ? "Failed" : "Passed"}: ${all.length} findings, ${byRule.size} distinct.`);
process.exitCode = failed ? 2 : all.length ? 1 : 0;
