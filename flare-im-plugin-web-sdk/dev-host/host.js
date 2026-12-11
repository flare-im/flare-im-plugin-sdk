// The mock host page. It plays the host and the engine for one framed bundle: the checks
// follow design 8.6 in order (envelope, bridge version, handshake, method, permission,
// operation, rate limit), with the protocol's limits and error codes.
const HOST_BRIDGE = 1;
const MAX_ENVELOPE_BYTES = 64 * 1024;
const MAX_HTTP_ENVELOPE_BYTES = 1024 * 1024 + 2 * MAX_ENVELOPE_BYTES;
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
const BRIDGE_ID = /^[A-Za-z0-9_.:-]{1,128}$/;
const PLUGIN_TARGET = /^(@[a-z][a-z0-9_]{0,31}|[a-z][a-z0-9_-]*(?:\.[a-z][a-z0-9_-]*)*)$/;
const RELATIVE_NAME = /^[a-z][a-z0-9_-]*(?:\.[a-z][a-z0-9_-]*)*$/;
const INPUT_NAME = /^[A-Za-z0-9_]{1,64}$/;
const DECIMAL_REVISION = /^[0-9]{1,20}$/;
const MAX_REVISION = 18446744073709551615n;
const STORAGE_KEY = /^[A-Za-z0-9_.:/-]{1,128}$/;
const encoder = new TextEncoder();
const size = (value) => encoder.encode(JSON.stringify(value) ?? "").length;
const $ = (id) => document.getElementById(id);

const config = await (await fetch("/__flare/config.json")).json();
const { bundle, methods } = config;
const hostMethods = new Set(config.hostMethods);
const sealedKinds = new Set(hostMethods.has("sealed.run") ? config.sealedKinds : []);
const approved = new Set(config.approvedPermissions ?? bundle.permissions);
const permissions = bundle.permissions.filter((p) => approved.has(p));
const transient = new Set(config.transientOperations);
const uploadSlots = new Map((bundle.uploads ?? []).map((slot) => [slot.id, slot]));
const uploadCapabilities = new Set(["camera", "selectImage", "selectFile", "documentCapture"]);
const uploadReads = new Set([...uploadSlots.values()].map((slot) => slot.readOperation));
const operations = bundle.operations.filter((op) => !transient.has(op) && !uploadReads.has(op));
const selectedFiles = new Map();
const sealedOperations = new Map(Object.entries(config.sealedOperations));
const protectedFiles = new Map(Object.entries(config.protectedFiles));
const flowKey = ({ pluginId, flow }) => JSON.stringify([pluginId ?? null, flow]);
const availableFlows = new Set(config.flowTargets.map(flowKey));
const flows = new Set(bundle.flows.map(flowKey).filter((key) => availableFlows.has(key)));
const offered = new Set(config.hostCapabilities ?? bundle.capabilities);
const knownCapabilities = new Set(methods.nativeCapabilities);
const capabilities = bundle.capabilities.filter((c) => knownCapabilities.has(c) && offered.has(c));
const mockHello = (await call("hello", {})).result ?? {};
const pluginId = config.hello.pluginId ?? mockHello.pluginId ?? "dev.plugin";
const navigationTargets = new Set([pluginId, ...config.navigationTargets]);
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
  httpFault: config.httpFault,
  revoked: false,
  flowEntry: false,
  recoveredFlowResult: config.recoveredFlowResult,
};

// ---- UI ------------------------------------------------------------------------------------
$("title").textContent = `${pluginId} / ${bundle.id}`;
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
$("host-back").addEventListener("click", () => close("host back"));
$("presentation").addEventListener("change", (e) => {
  state.presentation = e.target.value;
  load();
});
$("width").addEventListener("change", (e) => {
  const value = e.target.value;
  $("viewport").style.width = value.endsWith("%") ? value : `${value}px`;
});
$("http-fault").value = state.httpFault;
$("http-fault").addEventListener("change", (event) => {
  state.httpFault = event.target.value;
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
  state.flowEntry = config.flowEntry && state.presentation === "page";
  $("hostbar").hidden = state.presentation !== "page";
  $("host-title").textContent = "";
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

async function call(method, params, commandId) {
  const response = await fetch("/__flare/call", {
    method: "POST",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify({ method, params, commandId, ...(["plugin.http", "plugin.batch"].includes(method) ? { locale: state.locale, fault: state.httpFault } : {}) }),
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

  const id = typeof envelope.id === "string" && REQUEST_ID.test(envelope.id) ? envelope.id : null;
  try {
    const http = envelope.method === "plugin.http";
    if (size(envelope) > (http ? MAX_HTTP_ENVELOPE_BYTES : MAX_ENVELOPE_BYTES)) refuse("payload_too_large");
    if (!http && envelope.commandId != null) refuse("invalid_envelope");
    if (envelope.type !== "request" || !id || typeof envelope.method !== "string") refuse("invalid_envelope");
    if (!Number.isInteger(envelope.bridge) || envelope.bridge < 1) refuse("invalid_envelope");
    if (envelope.bridge > HOST_BRIDGE) refuse("unsupported_bridge");
    if (envelope.params !== undefined && envelope.params !== null && !object(envelope.params)) refuse("invalid_params");
    if (state.revoked) refuse("revoked");
    const method = envelope.method;
    const info = methods.methods[method];
    if (method !== "host.hello" && !state.greeted) refuse("not_ready");
    if (!Object.hasOwn(methods.methods, method) || info.since > envelope.bridge) refuse("method_not_found");
    const params = envelope.params ?? {};
    validateNewParams(method, params);
    authorize(method, info, params);
    if (!hostMethods.has(method) ||
      (method === "sealed.run" && !sealedKinds.has(sealedOperations.get(params.operation).kind))) {
      refuse("unavailable");
    }
    log("in", envelope);
    limit();
    if (info.operation) {
      if (state.running >= CONCURRENT_OPERATIONS) refuse("rate_limited");
      state.running++;
    }
    try {
      if (http || method === "plugin.batch") {
        const answer = await call(method, params, envelope.commandId);
        if (state.revoked) refuse("revoked");
        if (answer.error) post({ bridge: HOST_BRIDGE, id, type: "response", error: answer.error });
        else respond(id, answer.result);
      } else {
        respond(id, await handle(method, params));
      }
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

function validateNewParams(method, params) {
  const strict = (...known) => {
    if (Object.keys(params).some((key) => !known.includes(key))) refuse("invalid_params");
  };
  if (method === "sealed.run") {
    strict("operation", "input", "commandId");
    text(params.operation, 192);
    if (!object(params.input) || typeof params.commandId !== "string" || !BRIDGE_ID.test(params.commandId)) {
      refuse("invalid_params");
    }
    if (size(params.input) > MAX_INPUT_BYTES) refuse("payload_too_large");
  } else if (method === "flow.start") {
    strict("pluginId", "flow", "input");
    const flow = text(params.flow, 160);
    if (!flow.startsWith("flow.") || !RELATIVE_NAME.test(flow)) refuse("invalid_params");
    if (params.pluginId != null && !PLUGIN_TARGET.test(text(params.pluginId, 128))) refuse("invalid_params");
    if (size(params.input) > MAX_INPUT_BYTES) refuse("payload_too_large");
  } else if (method === "flow.complete") {
    strict("output");
    if (size(params.output) > MAX_INPUT_BYTES) refuse("payload_too_large");
  } else if (method === "ui.viewProtected") {
    strict("fileId", "upload");
    if (!BRIDGE_ID.test(text(params.fileId, 128)) || !INPUT_NAME.test(text(params.upload, 64))) {
      refuse("invalid_params");
    }
  } else if (method === "host.capability") {
    validateCapabilityParams(params);
  } else if (method === "ui.navigate" && params.pluginId != null) {
    strict("pluginId", "page", "arguments", "bundleRoute");
    const target = text(params.pluginId, 128);
    const page = text(params.page, target.startsWith("@") ? 160 : 192);
    if (!PLUGIN_TARGET.test(target) || params.bundleRoute != null ||
      (target.startsWith("@") && (!RELATIVE_NAME.test(page) || page.startsWith("plugin.")))) {
      refuse("invalid_params");
    }
  }
}

function validateCapabilityParams({ name, params }) {
  if (!knownCapabilities.has(name)) refuse("invalid_params");
  if (uploadCapabilities.has(name)) {
    if (!object(params) || typeof params.upload !== "string" || !INPUT_NAME.test(params.upload) ||
      Object.keys(params).some((key) => key !== "upload" && (name !== "documentCapture" || key !== "side")) ||
      (params.side != null && !["front", "back", "holding"].includes(params.side))) refuse("invalid_params");
  } else if (name === "reauthenticate") {
    const fields = ["action", "challengeOperation", "completeOperation", "expectedRevision", "purpose"];
    if (!object(params) || Object.keys(params).length !== fields.length ||
      !fields.every((key) => Object.hasOwn(params, key) && typeof params[key] === "string")) {
      refuse("invalid_params");
    }
    for (const value of [params.action, params.purpose]) {
      if (!value.trim() || encoder.encode(value).length > 128 || /[\x00-\x1f\x7f-\x9f]/.test(value)) {
        refuse("invalid_params");
      }
    }
    for (const operation of [params.challengeOperation, params.completeOperation]) {
      if (operation.length > 128 || !operation.includes(".") || !RELATIVE_NAME.test(operation)) {
        refuse("invalid_params");
      }
    }
    if (!DECIMAL_REVISION.test(params.expectedRevision) || BigInt(params.expectedRevision) > MAX_REVISION) {
      refuse("invalid_params");
    }
  }
}

function authorize(method, info, params) {
  if (info.need === "capability") {
    if (!bundle.capabilities.includes(params.name)) refuse("permission_denied");
    if (uploadCapabilities.has(params.name)) {
      if (state.presentation !== "page") refuse("permission_denied");
    } else if (!capabilities.includes(params.name)) refuse("permission_denied");
    if (params.name === "reauthenticate" &&
      ![params.params.challengeOperation, params.params.completeOperation]
        .every((operation) => transient.has(operation))) {
      refuse("permission_denied");
    }
  } else if (info.need && !permissions.includes(info.need)) {
    refuse("permission_denied");
  }
  if (method === "sealed.run") {
    const sealed = sealedOperations.get(params.operation);
    if (!sealed || !operations.includes(params.operation)) refuse("permission_denied");
    if (Object.hasOwn(params.input, sealed.field)) refuse("invalid_params");
  }
  if (method === "plugin.http" && config.httpRoutes.length === 0) refuse("not_found");
  if (method === "flow.start" && !flows.has(flowKey(params))) refuse("permission_denied");
  if (method === "flow.complete" && !state.flowEntry) refuse("permission_denied");
  if (method === "ui.navigate" && params.pluginId != null && !navigationTargets.has(params.pluginId)) {
    refuse("permission_denied");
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

async function mockSealedRun(params) {
  const dialog = $("sealed-dialog");
  const value = $("sealed-value");
  if (dialog.open) refuse("unavailable");
  value.inputMode = sealedOperations.get(params.operation).kind === "pin" ? "numeric" : "text";
  dialog.returnValue = "";
  const closed = new Promise((resolve) => dialog.addEventListener("close", resolve, { once: true }));
  dialog.showModal();
  await closed;
  value.value = "";
  if (dialog.returnValue !== "continue") refuse("cancelled");
  const result = await mocked("sealed.run", params);
  return { ...result, commandId: params.commandId };
}

function capabilityAvailable(name) {
  return !uploadCapabilities.has(name) || state.presentation === "page";
}

function availableMethods(openingCapabilities) {
  return Object.entries(methods.methods)
    .filter(([method, info]) => {
      if (!hostMethods.has(method) || (info.need && info.need !== "capability" && !permissions.includes(info.need))) {
        return false;
      }
      switch (method) {
        case "plugin.http":
          return config.httpRoutes.length > 0;
        case "plugin.batch":
          return config.httpRoutes.some((route) => route.method === "GET");
        case "sealed.run":
          return operations.some((op) => sealedKinds.has(sealedOperations.get(op)?.kind));
        case "flow.start":
          return flows.size > 0;
        case "flow.complete":
          return state.flowEntry;
        case "host.capability":
          return openingCapabilities.length > 0;
        default:
          return true;
      }
    })
    .map(([method]) => method);
}

function pickUpload(accept, capture) {
  const input = document.createElement("input");
  input.type = "file";
  input.accept = accept.join(",");
  if (capture) input.setAttribute("capture", "environment");
  return new Promise((resolve) => {
    input.addEventListener("change", () => resolve(input.files?.[0]), { once: true });
    input.addEventListener("cancel", () => resolve(undefined), { once: true });
    input.click();
  });
}

async function mockCapability(params) {
  if (!capabilities.includes(params.name)) refuse("unavailable");
  const { name } = params;
  if (!uploadCapabilities.has(name)) {
    const result = await mocked("host.capability", params);
    if (name !== "reauthenticate") {
      if (result == null) refuse("unavailable");
      return result;
    }
    if (!object(result) || !Object.hasOwn(result, "data")) refuse("internal");
    return { data: result.data };
  }
  const slot = uploadSlots.get(params.params.upload);
  if (!slot ||
    (name === "documentCapture" && (!slot.protected || !slot.accept.includes("image/jpeg"))) ||
    (["selectImage", "camera"].includes(name) && slot.accept.some((mime) => !mime.startsWith("image/")))) {
    refuse("permission_denied");
  }
  const accept = name === "documentCapture" ? ["image/jpeg"] : slot.accept;
  let file;
  let result = await mocked("host.capability", params);
  if (result == null) {
    file = await pickUpload(accept, name === "camera" || name === "documentCapture");
    if (!file) refuse("cancelled");
    result = { fileId: `dev-${window.crypto.randomUUID()}`, contentType: file.type, size: file.size };
  }
  if (state.revoked) refuse("revoked");
  const { fileId, contentType, size } = result;
  if (typeof fileId !== "string" || !BRIDGE_ID.test(fileId)) refuse("internal");
  if (!accept.includes(contentType) || !Number.isSafeInteger(size) || size <= 0 || size > slot.maxBytes) {
    refuse("invalid_params");
  }
  if (slot.protected) protectedFiles.set(fileId, { upload: slot.id, contentType });
  else if (file) selectedFiles.set(fileId, file);
  return { fileId, contentType, size };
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
      const openingCapabilities = capabilities.filter(capabilityAvailable);
      return {
        bridge: HOST_BRIDGE,
        pluginId,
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
        capabilities: openingCapabilities,
        methods: availableMethods(openingCapabilities),
        sealedKinds: [...sealedKinds],
        ...(savedState === undefined ? {} : { savedState }),
      };
    }
    case "sealed.run":
      return mockSealedRun(params);
    case "flow.start":
      if (!window.confirm(`Start simulated journey ${params.flow}?`)) return { status: "cancelled" };
      return mocked(method, params);
    case "flow.complete":
      state.flowEntry = false;
      toast("Simulated journey completed", "success");
      return null;
    case "ui.viewProtected": {
      const slot = uploadSlots.get(params.upload);
      const file = protectedFiles.get(params.fileId);
      if (!slot?.protected || !slot.readOperation || file?.upload !== slot.id) refuse("permission_denied");
      if (!file.contentType.startsWith("image/")) refuse("unavailable");
      window.alert("Simulated protected image viewer");
      return null;
    }
    case "people.resolve": {
      if (!Array.isArray(params.userIds) || params.userIds.length > MAX_PEOPLE) refuse("invalid_params");
      return mocked(method, params);
    }
    case "media.read":
      text(params.fileId, 128);
      if (protectedFiles.has(params.fileId)) refuse("not_found");
      if (selectedFiles.has(params.fileId)) {
        const file = selectedFiles.get(params.fileId);
        if (file.size > 4 * 1024 * 1024) refuse("payload_too_large");
        const url = await new Promise((resolve, reject) => {
          const reader = new window.FileReader();
          reader.onload = () => resolve(reader.result);
          reader.onerror = () => reject(reader.error);
          reader.readAsDataURL(file);
        });
        return { url, contentType: file.type, size: file.size };
      }
      return mocked(method, params);
    case "host.capability":
      return mockCapability(params);
    case "ui.navigate":
      if (!params.page === !params.bundleRoute) refuse("invalid_params");
      toast(`navigate → ${params.pluginId ? `${params.pluginId} / ` : ""}${params.page ?? params.bundleRoute}`, "info");
      return null;
    case "ui.close":
      close(params.result === undefined ? "ui.close" : `ui.close with ${JSON.stringify(params.result).slice(0, 80)}`);
      return null;
    case "ui.setTitle":
      $("host-title").textContent = text(params.title, MAX_MESSAGE_BYTES);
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
      if (state.subscribed.has("flow.result") && state.recoveredFlowResult) {
        emit("flow.result", state.recoveredFlowResult);
        state.recoveredFlowResult = undefined;
      }
      return null;
    case "diag.log":
      console[["debug", "info", "warn", "error"].includes(params.level) ? params.level : "log"](`[bundle] ${String(params.message).slice(0, 1024)}`);
      return null;
    default:
      refuse("method_not_found");
  }
}

load();
