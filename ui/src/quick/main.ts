import "../theme.css";
import { invoke } from "@tauri-apps/api/core";
import Quick from "./Quick.svelte";
import { applyCachedTheme } from "../lib/theme";

function report(what: unknown) {
  const text = what instanceof Error ? `${what.message}\n${what.stack ?? ""}` : String(what);
  void invoke("ui_error", { message: `quick: ${text}` }).catch(() => {});
}
window.addEventListener("error", (e) => report(e.error ?? e.message));
window.addEventListener("unhandledrejection", (e) => report(e.reason));

applyCachedTheme();
new Quick({ target: document.getElementById("app")! });
