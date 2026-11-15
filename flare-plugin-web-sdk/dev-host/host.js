// The mock host page. It plays the host and the engine for one framed bundle: the checks
// follow design 8.6 in order (envelope, bridge version, handshake, method, permission,
// operation, rate limit), with the protocol's limits and error codes.
const HOST_BRIDGE = 1;
const MAX_ENVELOPE_BYTES = 64 * 1024;
const MAX_INPUT_BYTES = 16 * 1024;
const REQUESTS_PER_SECOND = 20;
const CONCURRENT_OPERATIONS = 4;
const MAX_PEOPLE = 50;
const MAX_STORAGE_BYTES = 1024 * 1024;
const MAX_STORAGE_VALUE_BYTES = 64 * 1024;
const MAX_STORAGE_KEY_BYTES = 128;
const MAX_SAVED_STATE_BYTES = 64 * 1024;
const MAX_CLIPBOARD_BYTES = 16 * 1024;
const MAX_MESSAGE_BYTES = 512;
const MAX_RESIZE_HEIGHT = 4096;
const REQUEST_ID = /^[A-Za-z0-9_.:-]{1,64}$/;
const STORAGE_KEY = /^[A-Za-z0-9_.:/-]{1,128}$/;
const encoder = new TextEncoder();
const size = (value) => encoder.encode(JSON.stringify(value) ?? "").length;
const $ = (id) => document.getElementById(id);

const config = await (await fetch("/__flare/config.json")).json();
const { bundle, methods } = config;
const approved = new Set(config.approvedPermissions ?? bundle.permissions);
const permissions = bundle.permissions.filter((p) => approved.has(p));
const queryOperations = new Set(config.queryOperations ?? bundle.operations);
const transient = new Set(config.transientOperations);
const operations = bundle.operations.filter((op) => !transient.has(op));
const offered = new Set(config.hostCapabilities ?? bundle.capabilities);
const capabilities = bundle.capabilities.filter((c) => offered.has(c));
const mockHello = (await call("hello", {})).result ?? {};
const storageKey = `flare-dev-host:${bundle.id}:storage`;
const stateKey = `flare-dev-host:${bundle.id}:state`;

const state = {
  theme: "light",
  locale: bundle.locales[0] ?? "zh-CN",
  presentation: "page",
  visible: true,
  greeted: false,
  subscribed: new Set(),
  recent: [],
  running: 0,
  commands: 0,
  revoked: false,
};

// ---- UI ------------------------------------------------------------------------------------
$("title").textContent = `${config.hello.pluginId ?? mockHello.pluginId ?? "plugin"} / ${bundle.id}`;
for (const locale of new Set([...bundle.locales, "zh-CN", "en"])) {
  const option = document.createElement("option");
  option.textContent = locale;
  $("locale").append(option);
}
$("locale").value = state.locale;
$("theme").addEventListener("change", (e) => {
  state.theme = e.target.value;
  document.documentElement.dataset.theme = state.theme;
  emit("theme.changed", theme());
});
$("locale").addEventListener("change", (e) => {
  state.locale = e.target.value;
  emit("locale.changed", { locale: state.locale });
});
$("presentation").addEventListener("change", (e) => {
  state.presentation = e.target.value;
  load();
});
$("width").addEventListener("change", (e) => {
  const value = e.target.value;
  $("viewport").style.width = value.endsWith("%") ? value : `${value}px`;
});
$("visibility").addEventListener("click", () => {
  state.visible = !state.visible;
  $("visibility").textContent = state.visible ? "Hide" : "Show";
  emit("visibility.changed", { visible: state.visible });
});
$("catalog").addEventListener("click", () => emit("catalog.changed", {}));
$("revoke").addEventListener("click", () => {
  // Always delivered, then the host closes the opening.
  emit("lifecycle.revoked", { reason: "withdrawn" }, true);
  state.revoked = true;
  setTimeout(() => close("revoked: withdrawn"), 300);
});
$("reload").addEventListener("click", load);
$("clear").addEventListener("click", () => $("log").replaceChildren());

function log(direction, envelope, note) {
  const item = document.createElement("li");
  item.className = direction;
  const head = document.createElement("div");
  head.textContent = `${direction === "in" ? "→" : "←"} ${envelope.method ?? envelope.event ?? (envelope.error ? `error ${envelope.error.code}` : "result")}${envelope.id ? ` #${envelope.id}` : ""}${note ? ` — ${note}` : ""}`;
  const body = document.createElement("pre");
  body.textContent = JSON.stringify(envelope.params ?? envelope.result ?? envelope.payload ?? envelope.error ?? null, null, 2);
  item.append(head, body);
  $("log").prepend(item);
}

function toast(message, kind) {
  const node = document.createElement("div");
  node.className = `toast ${kind}`;
  node.textContent = message;
  $("toasts").append(node);
  setTimeout(() => node.remove(), 2500);
}

function close(text) {
  $("closed").hidden = false;
  $("closed").textContent = `Closed (${text}). Reload to open again.`;
  $("frame").removeAttribute("src");
}

function theme() {
  // The SDK writes the kit variables of the mode; a real host may override some in `tokens`.
  return { mode: state.theme, tokens: {} };
}

function load() {
  state.greeted = false;
  state.subscribed.clear();
  state.revoked = false;
  $("closed").hidden = true;
  $("frame").src = `/?flare-dev=${Date.now()}`;
}

// ---- Transport -----------------------------------------------------------------------------
function post(envelope) {
  log("out", envelope);
  $("frame").contentWindow?.postMessage(envelope, "*");
}
const respond = (id, result) => post({ bridge: HOST_BRIDGE, id, type: "response", result: result ?? null });
function fail(id, code, pluginCode) {
  const error = { code, messageKey: config.methods.errorKeys[code] ?? "plugin.bridge.internal" };
  if (pluginCode) error.pluginCode = pluginCode;
  post({ bridge: HOST_BRIDGE, id: id ?? null, type: "response", error });
}
function emit(event, payload, always = false) {
  if (!state.greeted || (!always && !state.subscribed.has(event))) return;
  post({ bridge: HOST_BRIDGE, type: "event", event, payload });
}

async function call(method, params) {
  const response = await fetch("/__flare/call", {
    method: "POST",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify({ method, params }),
  });
  return response.json();
}

class Refusal {
  constructor(code, pluginCode) {
    this.code = code;
    this.pluginCode = pluginCode;
  }
}
const refuse = (code) => {
  throw new Refusal(code);
};
const object = (value) => value !== null && typeof value === "object" && !Array.isArray(value);
const text = (value, max) => (typeof value === "string" && value.length > 0 && encoder.encode(value).length <= max ? value : refuse("invalid_params"));

window.addEventListener("message", async (event) => {
  if (event.source !== $("frame").contentWindow) return; // only this frame
  let envelope = event.data;
  if (typeof envelope === "string") {
    try {
      envelope = JSON.parse(envelope);
    } catch {
      return fail(null, "invalid_envelope");
    }
  }
  if (!object(envelope)) return fail(null, "invalid_envelope");
  log("in", envelope);
  const id = typeof envelope.id === "string" && REQUEST_ID.test(envelope.id) ? envelope.id : null;
  try {
    if (size(envelope) > MAX_ENVELOPE_BYTES) refuse("payload_too_large");
    if (envelope.type !== "request" || !id || typeof envelope.method !== "string") refuse("invalid_envelope");
    if (!Number.isInteger(envelope.bridge) || envelope.bridge < 1) refuse("invalid_envelope");
    if (envelope.bridge > HOST_BRIDGE) refuse("unsupported_bridge");
    if (envelope.params !== undefined && envelope.params !== null && !object(envelope.params)) refuse("invalid_params");
    if (state.revoked) refuse("revoked");
    const method = envelope.method;
    const info = methods.methods[method];
    if (method !== "host.hello" && !state.greeted) refuse("not_ready");
    if (!info || info.since > envelope.bridge) refuse("method_not_found");
    const params = envelope.params ?? {};
    authorize(method, info, params);
    limit();
    if (info.operation) {
      if (state.running >= CONCURRENT_OPERATIONS) refuse("rate_limited");
      state.running++;
    }
    try {
      respond(id, await handle(method, params));
    } finally {
      if (info.operation) state.running--;
    }
  } catch (failure) {
    if (failure instanceof Refusal) fail(id, failure.code, failure.pluginCode);
    else {
      console.error(failure);
      fail(id, "internal");
    }
  }
});

function authorize(method, info, params) {
  if (info.need === "capability") {
    if (!capabilities.includes(params.name)) refuse("permission_denied");
  } else if (info.need && !permissions.includes(info.need)) {
    refuse("permission_denied");
  }
  if (method === "plugin.query" || method === "plugin.command") {
    if (typeof params.operation !== "string") refuse("invalid_params");
    if (!operations.includes(params.operation)) refuse("permission_denied");
    if (method === "plugin.query" && !queryOperations.has(params.operation)) refuse("permission_denied");
    if (params.input !== undefined && !object(params.input)) refuse("invalid_params");
    if (size(params.input ?? {}) > MAX_INPUT_BYTES) refuse("payload_too_large");
  }
}

function limit() {
  const now = performance.now();
  state.recent = state.recent.filter((t) => now - t < 1000);
  if (state.recent.length >= REQUESTS_PER_SECOND) refuse("rate_limited");
  state.recent.push(now);
}

function storage() {
  try {
    return new Map(Object.entries(JSON.parse(localStorage.getItem(storageKey) ?? "{}")));
  } catch {
    return new Map();
  }
}
function saveStorage(map) {
  localStorage.setItem(storageKey, JSON.stringify(Object.fromEntries(map)));
}

async function mocked(method, params) {
  const answer = await call(method, params);
  if (answer.error) throw new Refusal(answer.error.code, answer.error.pluginCode);
  return answer.result;
}

async function handle(method, params) {
  switch (method) {
    case "host.hello": {
      state.greeted = true;
      let savedState;
      try {
        savedState = JSON.parse(sessionStorage.getItem(stateKey) ?? "null") ?? undefined;
      } catch {
        savedState = undefined;
      }
      return {
        bridge: HOST_BRIDGE,
        pluginId: "dev.plugin",
        version: "0.0.0-dev",
        contributionId: `${bundle.id}.page`,
        route: "/",
        arguments: {},
        ...mockHello,
        ...config.hello,
        locale: state.locale,
        theme: theme(),
        presentation: state.presentation,
        permissions,
        capabilities,
        ...(savedState === undefined ? {} : { savedState }),
      };
    }
    case "plugin.query":
      return mocked(method, params);
    case "plugin.command": {
      const commandId = params.commandId ?? `cmd-${++state.commands}`;
      const result = await mocked(method, { ...params, commandId });
      return { ...result, commandId };
    }
    case "people.resolve": {
      if (!Array.isArray(params.userIds) || params.userIds.length > MAX_PEOPLE) refuse("invalid_params");
      return mocked(method, params);
    }
    case "media.read":
      text(params.fileId, 128);
      return mocked(method, params);
    case "host.capability":
      return mocked(method, params);
    case "ui.navigate":
      if (!params.page === !params.bundleRoute) refuse("invalid_params");
      toast(`navigate → ${params.page ?? params.bundleRoute}`, "info");
      return null;
    case "ui.close":
      close(params.result === undefined ? "ui.close" : `ui.close with ${JSON.stringify(params.result).slice(0, 80)}`);
      return null;
    case "ui.setTitle":
      $("title").textContent = text(params.title, MAX_MESSAGE_BYTES);
      return null;
    case "ui.toast":
      toast(text(params.message, MAX_MESSAGE_BYTES), params.kind ?? "info");
      return null;
    case "ui.confirm": {
      const title = text(params.title, MAX_MESSAGE_BYTES);
      if (params.message) text(params.message, MAX_MESSAGE_BYTES);
      return { confirmed: window.confirm(params.message ? `${title}\n\n${params.message}` : title) };
    }
    case "ui.resize":
      if (!Number.isInteger(params.height) || params.height < 1 || params.height > MAX_RESIZE_HEIGHT) refuse("invalid_params");
      if (state.presentation === "page") return null; // sheets only
      $("frame").style.height = `${params.height}px`;
      return null;
    case "ui.openExternal": {
      const url = text(params.url, 2048);
      let parsed;
      try {
        parsed = new URL(url);
      } catch {
        refuse("invalid_params");
      }
      if (parsed.protocol !== "https:" || parsed.username || parsed.password) refuse("invalid_params");
      if (!window.confirm(`Open ${url} in the browser?`)) refuse("cancelled");
      window.open(url, "_blank", "noopener,noreferrer");
      return null;
    }
    case "ui.saveState":
      if (size(params.state) > MAX_SAVED_STATE_BYTES) refuse("payload_too_large");
      sessionStorage.setItem(stateKey, JSON.stringify(params.state ?? null));
      return null;
    case "storage.get": {
      if (!STORAGE_KEY.test(params.key ?? "")) refuse("invalid_params");
      return { value: storage().get(params.key) ?? null };
    }
    case "storage.set": {
      if (!STORAGE_KEY.test(params.key ?? "") || encoder.encode(params.key).length > MAX_STORAGE_KEY_BYTES) refuse("invalid_params");
      if (params.value === null || params.value === undefined) refuse("invalid_params");
      if (size(params.value) > MAX_STORAGE_VALUE_BYTES) refuse("payload_too_large");
      const map = storage();
      map.set(params.key, params.value);
      if (size(Object.fromEntries(map)) > MAX_STORAGE_BYTES) refuse("quota_exceeded");
      saveStorage(map);
      return null;
    }
    case "storage.remove": {
      if (!STORAGE_KEY.test(params.key ?? "")) refuse("invalid_params");
      const map = storage();
      map.delete(params.key);
      saveStorage(map);
      return null;
    }
    case "storage.keys": {
      const prefix = params.prefix ?? "";
      return { keys: [...storage().keys()].filter((k) => k.startsWith(prefix)).sort() };
    }
    case "clipboard.write":
      text(params.text, MAX_CLIPBOARD_BYTES);
      await navigator.clipboard?.writeText(params.text).catch(() => refuse("gesture_required"));
      return null;
    case "events.subscribe":
      if (!Array.isArray(params.topics) || params.topics.some((t) => !methods.events.includes(t))) refuse("invalid_params");
      for (const topic of params.topics) state.subscribed.add(topic);
      return null;
    case "diag.log":
      console[["debug", "info", "warn", "error"].includes(params.level) ? params.level : "log"](`[bundle] ${String(params.message).slice(0, 1024)}`);
      return null;
    default:
      refuse("method_not_found");
  }
}

load();
