import test from "node:test";
import assert from "node:assert/strict";
import { readFileSync, readdirSync } from "node:fs";

// The window's rules refuse blob: pictures, and the refusal is silent: the
// blurred wallpaper was made that way and never showed.
test("no picture is made as a blob while the window refuses them", () => {
  const conf = JSON.parse(readFileSync(new URL("../../src-tauri/tauri.conf.json", import.meta.url), "utf8"));
  const images = conf.app.security.csp.split(";").find((r: string) => r.trim().startsWith("img-src"));
  if (images.includes("blob:")) return;
  const src = new URL("../src/", import.meta.url);
  const makers = readdirSync(src, { recursive: true, encoding: "utf8" })
    .filter((f) => /\.(svelte|ts)$/.test(f))
    .filter((f) => readFileSync(new URL(f.replace(/\\/g, "/"), src), "utf8").includes("createObjectURL"));
  assert.deepEqual(makers, []);
});
