import { test } from "node:test";
import assert from "node:assert/strict";
import { markBody } from "../src/lib/providerMarks.ts";

test("antigravity mono mark renders a single clean path without masks or filters", () => {
  const svg = markBody("antigravity", true, 1);
  assert.ok(svg.includes('fill="currentColor"'));
  assert.ok(!svg.includes("<mask"), "mono antigravity should not use SVG masks");
  assert.ok(!svg.includes("<filter"), "mono antigravity should not use SVG filters");
});

test("color antigravity marks get unique SVG IDs per instance so hidden logos never break visible ones", () => {
  const a = markBody("antigravity", false, 11);
  const b = markBody("antigravity", false, 22);
  assert.ok(a.includes('id="lobe-icons-antigravity-0-_R_0_-11"'));
  assert.ok(a.includes('url(#lobe-icons-antigravity-0-_R_0_-11)'));
  assert.ok(b.includes('id="lobe-icons-antigravity-0-_R_0_-22"'));
  assert.ok(b.includes('url(#lobe-icons-antigravity-0-_R_0_-22)'));
  assert.notEqual(a, b);
});
