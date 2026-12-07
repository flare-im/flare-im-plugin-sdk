// The build-time mirror of the protocol's bundle rules (flare_im_plugin_sdk_protocol::bundle): paths,
// file types, limits, the entry document and script findings. It catches mistakes while
// building; `flare-plugin bundle verify` runs the protocol's own `check_archive` and is what
// the platform enforces.

export const MAX_WEB_BUNDLE_UNPACKED_BYTES = 20 * 1024 * 1024;
export const MAX_WEB_BUNDLE_FILES = 512;
export const MAX_WEB_BUNDLE_FILE_BYTES = 4 * 1024 * 1024;
export const MAX_WEB_BUNDLE_PATH_BYTES = 256;
export const BUNDLE_MANIFEST_ENTRY = "bundle.json";
export const FILE_TYPES = ["html", "js", "css", "json", "woff2", "png", "svg", "webp"];
export const BRIDGE_PERMISSIONS = [
  "plugin.query",
  "plugin.command",
  "ui.navigate",
  "ui.openExternal",
  "people.resolve",
  "media.read",
  "storage",
  "clipboard",
];

const encoder = new TextEncoder();
const bytes = (text) => encoder.encode(text).length;

/** `[a-z0-9._/-]`, at most 256 bytes, no empty, `.` or `..` segment, no hidden segment. */
export function isBundlePath(path) {
  return (
    typeof path === "string" &&
    path.length > 0 &&
    bytes(path) <= MAX_WEB_BUNDLE_PATH_BYTES &&
    /^[a-z0-9._/-]+$/.test(path) &&
    path.split("/").every((segment) => segment.length > 0 && !segment.startsWith("."))
  );
}

export function extension(path) {
  const name = path.slice(path.lastIndexOf("/") + 1);
  const dot = name.lastIndexOf(".");
  return dot > 0 ? name.slice(dot + 1) : undefined;
}

/** A name Rollup may emit, made a bundle path segment: lowercase, `[a-z0-9._-]`. */
export function bundleName(name) {
  const lowered = String(name ?? "")
    .toLowerCase()
    .replace(/[^a-z0-9._-]+/g, "-")
    .replace(/^[.-]+/, "")
    .replace(/-+/g, "-");
  return lowered || "asset";
}

/** Checks `bundle.json` the way `BundleManifest::validate` does, as far as it can without the plugin manifest. */
export function checkBundleManifest(manifest) {
  const problems = [];
  const allowed = new Set(["id", "entry", "bridge", "permissions", "operations", "capabilities", "locales"]);
  if (!manifest || typeof manifest !== "object" || Array.isArray(manifest)) return ["bundle.json is not an object"];
  for (const key of Object.keys(manifest)) if (!allowed.has(key)) problems.push(`bundle.json: unknown field ${key}`);
  if (typeof manifest.id !== "string" || !/^[a-z0-9][a-z0-9-]{0,63}$/.test(manifest.id)) problems.push("bundle.json: id is [a-z0-9][a-z0-9-]{0,63}");
  if (!Number.isInteger(manifest.bridge) || manifest.bridge < 1) problems.push("bundle.json: bridge is a version from 1");
  const entry = manifest.entry ?? "index.html";
  if (!isBundlePath(entry) || extension(entry) !== "html") problems.push("bundle.json: entry is a bundle path ending .html");
  for (const permission of manifest.permissions ?? []) {
    if (!BRIDGE_PERMISSIONS.includes(permission)) problems.push(`bundle.json: unknown permission ${permission}`);
  }
  const operations = manifest.operations ?? [];
  if (!Array.isArray(operations) || operations.length > 64) problems.push("bundle.json: at most 64 operations");
  if (new Set(operations).size !== operations.length) problems.push("bundle.json: duplicate operation");
  const locales = manifest.locales ?? [];
  if (!Array.isArray(locales) || locales.length > 32) problems.push("bundle.json: at most 32 locales");
  if (new Set(locales).size !== locales.length) problems.push("bundle.json: duplicate locale");
  return problems;
}

const EVENT_ATTRIBUTE = /<[a-z][^>]*\s(on[a-z]+)\s*=/i;
const SCRIPT_TAG = /<script\b([^>]*)>([\s\S]*?)<\/script\s*>/gi;
const LINK_TAG = /<link\b([^>]*)>/gi;
const FORBIDDEN = /<(base|iframe|frame|frameset|object|embed|portal)\b/i;
const META_REFRESH = /<meta\b[^>]*\bhttp-equiv\s*=/i;
const SCRIPT_URL = /(javascript|vbscript)\s*:/i;

function attribute(attributes, name) {
  const match = new RegExp(`\\b${name}\\s*=\\s*(?:"([^"]*)"|'([^']*)'|([^\\s>]+))`, "i").exec(attributes);
  return match ? (match[1] ?? match[2] ?? match[3] ?? "") : undefined;
}

/** Relative: no scheme, no leading `/` or `\` (covers `//host`). */
export function isRelativeReference(reference) {
  const decoded = reference.replace(/&#x([0-9a-f]+);?/gi, (_, h) => String.fromCodePoint(Number.parseInt(h, 16)))
    .replace(/&#(\d+);?/g, (_, d) => String.fromCodePoint(Number(d)))
    .replace(/&colon;/gi, ":")
    .trim();
  return !/^[a-z][a-z0-9+.-]*:/i.test(decoded) && !/^[/\\]/.test(decoded);
}

/** The entry document rules of `check_entry_html`, roughly: what the build can catch early. */
export function checkEntryHtml(html) {
  const problems = [];
  const withoutComments = html.replace(/<!--[\s\S]*?-->/g, "");
  for (const match of withoutComments.matchAll(SCRIPT_TAG)) {
    const src = attribute(match[1], "src");
    if (src === undefined) problems.push("inline script (scripts must be files)");
    else if (!isRelativeReference(src)) problems.push(`external script ${src}`);
    if (src !== undefined && match[2].trim()) problems.push("script with inline content");
  }
  for (const match of withoutComments.matchAll(LINK_TAG)) {
    const href = attribute(match[1], "href");
    if (href !== undefined && !isRelativeReference(href)) problems.push(`external link ${href}`);
  }
  const event = EVENT_ATTRIBUTE.exec(withoutComments);
  if (event) problems.push(`event attribute ${event[1]}`);
  if (SCRIPT_URL.test(withoutComments)) problems.push("javascript: address");
  const forbidden = FORBIDDEN.exec(withoutComments);
  if (forbidden) problems.push(`element <${forbidden[1].toLowerCase()}>`);
  if (META_REFRESH.test(withoutComments)) problems.push("<meta http-equiv>");
  return problems;
}

/** What `scan_script` warns about: `eval(`, `new Function(`, `import(` of an absolute address. */
export function scanScript(text) {
  const findings = [];
  const calls = (needle) => {
    let index = text.indexOf(needle);
    while (index !== -1) {
      const before = index > 0 ? text[index - 1] : "";
      if (!/[A-Za-z0-9_$.]/.test(before)) return true;
      index = text.indexOf(needle, index + 1);
    }
    return false;
  };
  if (calls("eval(")) findings.push("eval");
  if (calls("new Function(")) findings.push("new_function");
  if (/\bimport\(\s*["'`](?:[a-z][a-z0-9+.-]*:|\/\/)/i.test(text)) findings.push("external_import");
  return findings;
}

/**
 * Checks the files of a build (path → text or bytes, without `bundle.json`). Returns refusals
 * (`errors`) and script findings (`findings`, refused by the preset unless allowed).
 */
export function checkFiles(files, entry = "index.html") {
  const errors = [];
  const findings = [];
  let total = 0;
  const paths = Object.keys(files);
  if (paths.length + 1 > MAX_WEB_BUNDLE_FILES) errors.push(`more than ${MAX_WEB_BUNDLE_FILES} files`);
  if (!paths.includes(entry)) errors.push(`missing entry ${entry}`);
  for (const path of paths) {
    const content = files[path];
    const size = typeof content === "string" ? bytes(content) : content.byteLength;
    total += size;
    if (path === BUNDLE_MANIFEST_ENTRY) {
      errors.push("bundle.json is written by the preset from the project's bundle.json");
      continue;
    }
    if (!isBundlePath(path)) {
      errors.push(`${path}: paths are lowercase [a-z0-9._/-] within 256 bytes, no hidden segments`);
      continue;
    }
    const ext = extension(path);
    if (ext === "html" ? path !== entry : !FILE_TYPES.includes(ext)) {
      errors.push(`${path}: file type not allowed (html entry, ${FILE_TYPES.filter((t) => t !== "html").join(", ")})`);
    }
    if (size > MAX_WEB_BUNDLE_FILE_BYTES) errors.push(`${path}: larger than 4 MiB`);
    const text = typeof content === "string" ? content : ext === "js" || ext === "css" || ext === "html" ? new TextDecoder().decode(content) : "";
    if (ext === "js") for (const code of scanScript(text)) findings.push({ path, code });
    if (ext === "css" && /url\(\s*["']?(?:https?:|\/\/)/i.test(text)) {
      errors.push(`${path}: external url() (the CSP only loads bundle files)`);
    }
    if (path === entry) for (const problem of checkEntryHtml(text)) errors.push(`${path}: ${problem}`);
  }
  if (total > MAX_WEB_BUNDLE_UNPACKED_BYTES) errors.push("files exceed 20 MiB");
  return { errors, findings };
}
