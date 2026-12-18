/** How a project looks wherever it shows (Settings, the composer's project
 *  menu): a rounded square with its initial, or the one or two characters
 *  chosen for it, tinted with a colour from this palette. The project note
 *  keeps the palette name (parzi-core brain.rs, `color:` and `icon:`). */

export const PROJECT_COLORS: readonly { id: string; label: string; value: string }[] = [
  { id: "slate", label: "Slate", value: "#7c8594" },
  { id: "red", label: "Red", value: "#e5534b" },
  { id: "orange", label: "Orange", value: "#e0823d" },
  { id: "amber", label: "Amber", value: "#d4a72c" },
  { id: "green", label: "Green", value: "#46b46e" },
  { id: "teal", label: "Teal", value: "#2fa7a0" },
  { id: "blue", label: "Blue", value: "#4c8df6" },
  { id: "violet", label: "Violet", value: "#8d6cf0" },
  { id: "pink", label: "Pink", value: "#de5fa6" },
];

/** The project's colour, or "" for none (or one this palette no longer has). */
export function projectTint(color: string | null | undefined): string {
  return PROJECT_COLORS.find((c) => c.id === color)?.value ?? "";
}

/** What the icon shows: the chosen characters, else the title's initial. */
export function projectGlyph(title: string, icon: string | null | undefined): string {
  const chosen = (icon ?? "").trim();
  if (chosen) return [...chosen].slice(0, 2).join("");
  return ([...title.trim()][0] ?? "?").toUpperCase();
}
