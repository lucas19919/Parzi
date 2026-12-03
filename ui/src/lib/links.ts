import { api } from "./api";
import { scrollToHeading } from "./headings";
import { toast, toastError } from "./toast";
import { fileLink, fileUriPath, isBranchLike, joinPath, localFileSafety, safeDecode, splitHref, webLink } from "./linkRules";

export interface OpenFileDetail {
  path: string;
  hash?: string;
  fallbackNote?: string;
}

export interface OpenNoteDetail {
  path: string;
  hash?: string;
  fallbackDisk?: string;
}

async function copyText(text: string, label: string) {
  try {
    await navigator.clipboard.writeText(text);
    toast(`Copied ${label.length > 32 ? `${label.slice(0, 32)}…` : label}`);
  } catch (e) {
    toastError(e);
  }
}

function dispatchOpenFile(path: string, hash?: string, fallbackNote?: string) {
  const detail: OpenFileDetail = { path: path.replace(/:\d+(?:[-:]\d+)?$/, "") };
  if (hash) detail.hash = hash;
  if (fallbackNote) detail.fallbackNote = fallbackNote;
  document.dispatchEvent(new CustomEvent<OpenFileDetail>("parzi:open-file", { detail }));
}

function dispatchOpenSafe(rawPath: string, hash?: string, fallbackNote?: string) {
  const safe = localFileSafety(rawPath);
  if (!safe.ok) {
    toast(safe.reason, true);
    return;
  }
  dispatchOpenFile(safe.path, hash, fallbackNote);
}

function openNote(path: string, hash?: string, fallbackDisk?: string) {
  const unlined = path.split("#")[0].replace(/:\d+(?:[-:]\d+)?$/, "");
  const detail: OpenNoteDetail = { path: unlined };
  if (hash) detail.hash = hash;
  if (fallbackDisk) detail.fallbackDisk = fallbackDisk;
  document.dispatchEvent(new CustomEvent<OpenNoteDetail>("parzi:open-note", { detail }));
}

function scrollCurrentDoc(anchor: HTMLElement, rawHash: string) {
  const root = anchor.closest<HTMLElement>(".doc, .msg") ?? document.body;
  if (!scrollToHeading(root, rawHash, true)) {
    const label = safeDecode(rawHash.replace(/^#/, "")).trim();
    if (label) toast(`Couldn't find section "${label}".`);
  }
}

async function openFileUri(href: string, folder: string, workspaceFolder: string) {
  const { hash } = splitHref(href);
  const link = fileLink(href);
  if (link.kind === "refuse") {
    toast(link.reason, true);
    return;
  }
  if (link.kind === "note") {
    const disk = fileUriPath(href);
    const inBrain = !!disk && /[\\/]\.parzi[\\/]brain[\\/]/i.test(disk);
    if (disk && !inBrain) {
      const found = await api.resolveLocalLink(disk, "", "").catch(() => null);
      if (found) {
        dispatchOpenSafe(found, hash, link.path);
        return;
      }
    }
    openNote(link.path, hash, disk ?? undefined);
    return;
  }
  const found = await api.resolveLocalLink(link.path, folder, workspaceFolder).catch(() => null);
  dispatchOpenSafe(found ?? link.path, hash);
}

/**
 * `folder` is where relative links resolve (usually the open file's directory).
 * `noteDir` is set when the link sits in a vault note, so `other.md` or `../x.md`
 * there opens the note beside it. `workspaceFolder` is the session/project root,
 * used as a fallback for repo-relative and leading-slash links.
 */
export async function handleLinkClick(
  e: MouseEvent,
  folder = "",
  noteDir: string | null = null,
  workspaceFolder = "",
): Promise<boolean> {
  const anchor = (e.target as HTMLElement).closest?.("a");
  if (!anchor) return false;
  e.preventDefault();
  e.stopPropagation();
  const href = (anchor.getAttribute("href") ?? "").trim();
  if (!href) return true;

  // In-page ToC / anchor link (`#section-name`).
  if (href.startsWith("#")) {
    scrollCurrentDoc(anchor, href);
    return true;
  }

  // A commit SHA, UUID or range chip copies on click: there is nowhere
  // to open it to without a known remote.
  const ref = safeDecode(href.split("#")[0]);
  if (
    /^[0-9a-f]{7,40}(\.{2,3}[0-9a-f]{7,40})?$/i.test(ref) ||
    /^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/i.test(ref)
  ) {
    await copyText(ref, ref);
    return true;
  }

  if (href.startsWith("brain://") || href.startsWith("parzi:note/")) {
    const { path: rawPath, hash } = splitHref(href.replace(/^(brain:\/\/|parzi:note\/)/, ""));
    if (!rawPath) {
      if (hash) scrollCurrentDoc(anchor, hash);
      return true;
    }
    const base = folder || workspaceFolder;
    const vaultRoot = /^(projects|notes|widgets)\//i.test(rawPath);
    if (noteDir === null && base && !vaultRoot) {
      const disk = await api.resolveLocalLink(rawPath, folder, workspaceFolder).catch(() => null);
      if (disk) {
        dispatchOpenSafe(disk, hash, rawPath);
        return true;
      }
    }
    const notePath =
      noteDir !== null && !vaultRoot && !/^([a-z]:\/|\/)/i.test(rawPath) ? joinPath(noteDir || ".", rawPath) : rawPath;
    const fallbackDisk = base ? await api.resolveLocalLink(rawPath, folder, workspaceFolder).catch(() => null) : null;
    openNote(notePath, hash, fallbackDisk ?? undefined);
    return true;
  }

  if (/^file:/i.test(href)) {
    await openFileUri(href, folder, workspaceFolder);
    return true;
  }

  if (!/^https?:\/\//i.test(href)) {
    const { path, hash } = splitHref(href);
    if (!path) {
      if (hash) scrollCurrentDoc(anchor, hash);
      return true;
    }
    const vaultRoot = /^(projects|notes|widgets)\//i.test(path);
    if (noteDir !== null) {
      const notePath = vaultRoot || /^([a-z]:\/|\/)/i.test(path) ? path : joinPath(noteDir || ".", path);
      const fallbackDisk = workspaceFolder
        ? await api.resolveLocalLink(path, workspaceFolder, "").catch(() => null)
        : null;
      openNote(notePath, hash, fallbackDisk ?? undefined);
      return true;
    }
    if (/^[a-z][a-z0-9+.-]*:(?![/\\\d])/i.test(path)) {
      toast("That link can't be opened.", true);
      return true;
    }
    const gitBase = workspaceFolder || folder;
    if (isBranchLike(path)) {
      // A real branch copies; anything else falls through to a file open.
      let branch = false;
      if (gitBase) {
        const names = await api.gitBranches(gitBase).then((b) => b.all ?? [], () => [] as string[]);
        branch = names.includes(path) || names.includes(path.replace(/^origin\//, ""));
      }
      if (branch || !gitBase) {
        await copyText(path, `branch ${path}`);
        return true;
      }
    }
    const hasBase = Boolean(folder || workspaceFolder);
    const isAbs = /^([a-z]:\/|\/)/i.test(path);
    if (hasBase || isAbs) {
      const resolved = await api.resolveLocalLink(path, folder, workspaceFolder).catch(() => null);
      if (resolved) {
        dispatchOpenSafe(resolved, hash);
        return true;
      }
      if (vaultRoot) {
        openNote(path, hash);
        return true;
      }
      const fallbackPath = isAbs ? path : joinPath(folder || workspaceFolder, path);
      const fallbackNote = /\.(md|markdown)$/i.test(path) ? path : undefined;
      dispatchOpenSafe(fallbackPath, hash, fallbackNote);
      return true;
    }
    if (vaultRoot || /\.(md|markdown)$/i.test(path)) {
      openNote(path, hash);
    } else {
      toast("That link can't be opened.", true);
    }
    return true;
  }

  const link = webLink(href);
  if (link.kind === "refuse") {
    toast(link.reason, true);
    return true;
  }
  document.dispatchEvent(new CustomEvent<string>("parzi:open-page", { detail: link.url }));
  return true;
}
