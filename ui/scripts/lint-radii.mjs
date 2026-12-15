// Checks corners on the rendered mock UI, which the static token lint cannot:
// no element anywhere has a corner off the scale, every control up to a tall
// row (button, tab, input, row) has the one control corner (--radius-ctl)
// wherever it sits, and no picture of 16px or more has the mark corner.
// Taller clickable things are cards and take the box corner (--radius).
// Controls draw no outline either: they show by fill, so a button, tab,
// field or chip with a visible border all round (or a 1px ring) is flagged.
//
//   npm run dev            (in another terminal)
//   npm run lint:radii     (PARZI_UI_URL overrides the mock address)
//
// Uses Playwright from the machine (`npm i -g playwright` or PLAYWRIGHT=path).
const BASE = process.env.PARZI_UI_URL ?? "http://localhost:1420/mock.html";
const VIEWS = {
  home: "view=home",
  session: "view=session",
  question: "view=session&question=1",
  approval: "view=session&approval=1",
  manager: "view=manager",
  settings: "view=settings",
  setup: "view=setup",
  page: "view=page",
};
// Popovers close with Escape before the next one opens; tabs stay.
const POPOVERS = new Set(["home", "session"]);
const CLICKS = {
  home: [".ob .where-name", ".pane .edge"],
  session: [".ob .model", ".ob .perm-btn"],
  settings: [2, 3, 4].map((i) => `.sections > :nth-child(${i})`),
  setup: [2, 3].map((i) => `header .page-tabs > :nth-child(${i})`),
};

const { chromium } = await import(process.env.PLAYWRIGHT ?? "playwright").catch(async () => {
  const { execSync } = await import("node:child_process");
  const root = execSync("npm root -g").toString().trim();
  return import(`${root}/playwright/index.mjs`);
});

function check() {
  const probe = document.createElement("i");
  document.body.append(probe);
  probe.style.borderRadius = "var(--radius)";
  const box = parseFloat(getComputedStyle(probe).borderTopLeftRadius);
  probe.style.borderRadius = "var(--radius-sm)";
  const mark = parseFloat(getComputedStyle(probe).borderTopLeftRadius);
  probe.style.borderRadius = "var(--radius-ctl)";
  const ctl = parseFloat(getComputedStyle(probe).borderTopLeftRadius);
  probe.style.height = "var(--h-row-lg)";
  const tall = parseFloat(getComputedStyle(probe).height) || 46;
  probe.remove();
  const scale = new Set([0, mark, ctl, box]);
  const found = [];
  const name = (el) => {
    const cls = [...el.classList].filter((c) => !c.startsWith("s-") && !c.startsWith("svelte-"));
    const parent = el.parentElement;
    const pc = parent ? [...parent.classList].filter((c) => !c.startsWith("s-") && !c.startsWith("svelte-")) : [];
    return `${parent ? parent.tagName.toLowerCase() + (pc.length ? "." + pc.join(".") : "") + " > " : ""}${el.tagName.toLowerCase()}${cls.length ? "." + cls.join(".") : ""}`;
  };
  for (const el of document.querySelectorAll("body *")) {
    if (el.closest(".preview, .art iframe, .msg, .viz, .switch, .slider")) continue;
    const cs = getComputedStyle(el);
    if (cs.display === "none" || cs.visibility === "hidden") continue;
    const r = el.getBoundingClientRect();
    if (r.width < 2 || r.height < 2) continue;
    const corners = [cs.borderTopLeftRadius, cs.borderTopRightRadius, cs.borderBottomRightRadius, cs.borderBottomLeftRadius];
    if (corners.some((c) => c.endsWith("%"))) continue;
    const px = corners.map(parseFloat);
    const odd = px.filter((c) => !scale.has(c) && c < 999);
    if (odd.length) {
      found.push(`${name(el)} ${Math.round(r.width)}x${Math.round(r.height)}: corner ${odd[0]}px is off the scale`);
      continue;
    }
    const control = el.matches("button, input:not([type=range]), select, textarea, [role=button], [role=tab], [role=option], [role=menuitem]");
    const rounded = px.filter((c) => c > 0 && c < 999);
    if (control && r.width >= 16 && r.height >= 16 && r.height <= tall && rounded.some((c) => c !== ctl)) {
      found.push(`${name(el)} ${Math.round(r.width)}x${Math.round(r.height)}: a control has a ${rounded.find((c) => c !== ctl)}px corner, use --radius-ctl`);
    }
    // The open tab in the title bar sits on the wallpaper like the card under it, with the card's edge.
    if (control && r.height <= tall && !el.matches(".topbar :is(.tab, .info-tab).active")) {
      const seen = (c) => c && c !== "transparent" && !/,\s*0\)$/.test(c) && !/\/\s*0\)$/.test(c);
      const all = ["Top", "Right", "Bottom", "Left"].every((s) => parseFloat(cs[`border${s}Width`]) > 0 && cs[`border${s}Style`] !== "none" && seen(cs[`border${s}Color`]));
      const ring = /(^|,\s*)(inset )?[^,]*0px 0px 0px 1px/.test(cs.boxShadow) && cs.boxShadow !== "none";
      if ((all || ring) && !el.matches(":focus-visible")) found.push(`${name(el)} ${Math.round(r.width)}x${Math.round(r.height)}: a control draws an outline, show it by fill`);
    }
    if (el.matches("img") && r.width >= 16 && r.height >= 16 && px.some((c) => c === mark)) {
      found.push(`${name(el)} ${Math.round(r.width)}x${Math.round(r.height)}: a picture has the mark corner, use --radius`);
    }
  }
  return found;
}

const browser = await chromium.launch();
const page = await browser.newPage({ viewport: { width: 1280, height: 800 } });
const problems = new Set();
for (const [view, query] of Object.entries(VIEWS)) {
  await page.goto(`${BASE}?${query}`);
  await page.waitForSelector("html[data-app-ready]", { timeout: 15000 });
  await page.waitForTimeout(600);
  for (const p of await page.evaluate(check)) problems.add(`${view}: ${p}`);
  for (const sel of CLICKS[view] ?? []) {
    await page.click(sel, { timeout: 3000 }).catch(() => problems.add(`${view}: could not open ${sel}`));
    await page.waitForTimeout(300);
    for (const p of await page.evaluate(check)) problems.add(`${view}: ${p}`);
    if (POPOVERS.has(view)) await page.keyboard.press("Escape");
  }
}
await browser.close();
if (problems.size) {
  console.error([...problems].join("\n"));
  console.error(`\n${problems.size} radius problems`);
  process.exit(1);
}
console.log("radii ok");
