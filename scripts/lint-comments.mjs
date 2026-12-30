// A comment is two lines at most: why, not what. Command help in parzi-cli is exempt.
import { execSync } from "node:child_process";
import { existsSync, readFileSync } from "node:fs";

const MAX = 2;
const files = execSync("git ls-files -co --exclude-standard", { encoding: "utf8" })
  .split("\n")
  .filter((f) => /\.(rs|ts|svelte|css|mjs|js|html)$/.test(f) && !f.startsWith("crates/parzi-cli/") && existsSync(f));
const EXEMPT = /SAFETY|svelte-ignore|eslint|@ts-/;

const long = [];
for (const file of files) {
  const lines = readFileSync(file, "utf8").split(/\r?\n/);
  for (let i = 0; i < lines.length; ) {
    const mark = lines[i].trim().match(/^(\/\/[/!]?|\/\*|<!--)/)?.[1];
    let end = i + 1;
    if (mark === "/*" || mark === "<!--") {
      const close = mark === "/*" ? "*/" : "-->";
      while (end <= lines.length && !lines[end - 1].includes(close)) end++;
    } else if (mark) {
      while (end < lines.length && lines[end].trim().match(/^(\/\/[/!]?)/)?.[1] === mark) end++;
    }
    if (mark && end - i > MAX && !EXEMPT.test(lines.slice(i, end).join(" "))) long.push(`${file}:${i + 1} (${end - i} lines)`);
    i = end;
  }
}

if (long.length) {
  console.error(`${long.join("\n")}\n\n${long.length} comments over ${MAX} lines`);
  process.exit(1);
}
console.log("comments ok");
