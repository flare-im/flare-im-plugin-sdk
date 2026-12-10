import { mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { runInNewContext } from "node:vm";
import { Window, type HTMLInputElement, type HTMLSelectElement } from "happy-dom";
import { createServer } from "vite";
import { expect, it, vi } from "vitest";
import { flareDevHost } from "../dev-host/index.mjs";

import type { BridgeEnvelope, HelloResult, HostCapabilityResult, ReauthenticateParams, SealedField } from "../src/types.gen";

const readHost = (file: string) => readFileSync(new URL(`../dev-host/${file}`, import.meta.url), "utf8");
const methods = JSON.parse(readHost("bridge-methods.gen.json"));
const OPERATION = "plugin.example.verify";
const SEALED: SealedField = { kind: "pin", field: "code", prompt: "Enter your code to verify" };
const FILE = "private-1";
const CAPTURED = { fileId: FILE, contentType: "image/jpeg", size: 12 };
const UPLOADS = [
  { id: "front", protected: true, accept: ["image/jpeg", "application/pdf"], maxBytes: 1024, readOperation: "example.docs.read_own" },
  { id: "ordinary", protected: false, accept: ["image/jpeg"], maxBytes: 1024, readOperation: "example.docs.read_own" },
];
const REAUTH: ReauthenticateParams = {
  action: "reset",
  challengeOperation: "plugin.example.security_code.challenge",
  completeOperation: "plugin.example.security_code.complete",
  expectedRevision: "18446744073709551615",
  purpose: "securityCode",
};
const FLOW = { pluginId: "@funds", flow: "flow.pay" };

async function host(
  options = {},
  capabilityResults: Record<"reauthenticate" | "documentCapture", HostCapabilityResult> = {
    reauthenticate: { data: { verified: true } },
    documentCapture: CAPTURED,
  },
) {
  const window = new Window({ url: "http://localhost" });
  const { document } = window;
  document.write(readHost("host.html"));
  const postMessage = vi.fn<(message: BridgeEnvelope) => void>();
  const frame = document.getElementById("frame")!;
  const source = { postMessage };
  Object.defineProperties(frame, { contentWindow: { value: source }, src: { writable: true } });

  const config = {
    methods,
    bundle: {
      id: "test", bridge: 1, operations: [OPERATION], flows: [FLOW], uploads: UPLOADS,
      permissions: ["plugin.http", "flow", "ui.navigate", "media.read"],
      capabilities: ["documentCapture", "reauthenticate"], locales: [],
    },
    httpRoutes: [],
    httpFault: "none",
    transientOperations: [REAUTH.challengeOperation, REAUTH.completeOperation],
    sealedOperations: { [OPERATION]: SEALED },
    flowTargets: [FLOW],
    flowEntry: false,
    recoveredFlowResult: { status: "cancelled" },
    navigationTargets: ["@funds"],
    hostMethods: Object.keys(methods.methods),
    sealedKinds: ["pin", "password"],
    protectedFiles: {
      [FILE]: { upload: "front", contentType: "image/jpeg" },
      "private-pdf": { upload: "front", contentType: "application/pdf" },
    },
    hello: { pluginId: "plugin.example" },
    ...options,
  };
  const mock = vi.fn((method: string, params: Record<string, unknown>) => {
    switch (method) {
      case "hello": return { pluginId: "plugin.example" };
      case "sealed.run": return { data: { verified: true } };
      case "flow.start": return { status: "completed", output: { state: "done" } };
      case "host.capability": return params.name === "reauthenticate"
        ? capabilityResults.reauthenticate : capabilityResults.documentCapture;
    }
  });
  const fetch = async (url: string, request?: { body: string }) => {
    if (url === "/__flare/config.json") return { json: () => config };
    expect(url).toBe("/__flare/call");
    const { method, params } = JSON.parse(request!.body);
    return { json: () => ({ result: mock(method, params) }) };
  };
  const confirm = vi.fn(() => true);
  const alert = vi.fn();
  Object.assign(window, { confirm, alert });
  await runInNewContext(`(async () => { ${readHost("host.js")} })()`, {
    document, window, fetch, TextEncoder, performance,
    sessionStorage: window.sessionStorage, setTimeout: window.setTimeout.bind(window),
  });

  let next = 0;
  async function request(method: string, params: object) {
    const id = `test-${++next}`;
    window.dispatchEvent(new window.MessageEvent("message", {
      source: source as unknown as Window,
      data: { bridge: 1, id, type: "request", method, params },
    }));
    return vi.waitFor(() => {
      const reply = postMessage.mock.calls.find(([message]) => message.id === id)?.[0];
      expect(reply).toBeDefined();
      return reply!;
    });
  }
  const hello = (await request("host.hello", {})).result as HelloResult;
  return { window, document, request, postMessage, mock, confirm, alert, hello };
}

it("keeps the simulated sealed input in the host and refuses bridge-supplied secrets", async () => {
  const { window, document, request, mock, postMessage } = await host();
  try {
    const params = { operation: OPERATION, input: {}, commandId: "request-1" };
    const dialog = document.querySelector("dialog")!;
    const input = document.querySelector<HTMLInputElement>("dialog input")!;
    const run = request("sealed.run", params);
    expect(dialog.open).toBe(true);
    expect(dialog.textContent).toContain("Simulated sealed input");
    expect(input.type).toBe("password");
    input.value = "TEST-ONLY";
    dialog.close("continue");
    expect((await run).result).toEqual({ data: { verified: true }, commandId: "request-1" });
    expect(input.value).toBe("");
    expect(mock).toHaveBeenCalledWith("sealed.run", params);
    expect(JSON.stringify(postMessage.mock.calls)).not.toContain("TEST-ONLY");

    expect((await request("plugin.http", { method: "GET", path: "/verify" })).error?.code).toBe("not_found");
    expect((await request("sealed.run", { ...params, input: { code: "TEST-ONLY" } })).error?.code).toBe("invalid_params");
    expect(document.getElementById("log")?.textContent).not.toContain("TEST-ONLY");
    const cancelled = request("sealed.run", params);
    dialog.close("cancel");
    expect((await cancelled).error?.code).toBe("cancelled");
    expect(mock.mock.calls.filter(([method]) => method === "sealed.run")).toHaveLength(1);
  } finally {
    await window.happyDOM.close();
  }
});

it("simulates journeys and a protected viewer within the configured opening", async () => {
  const { window, request, confirm, alert, postMessage } = await host({ flowEntry: true });
  try {
    expect((await request("flow.start", FLOW)).result).toEqual({ status: "completed", output: { state: "done" } });
    confirm.mockReturnValueOnce(false);
    expect((await request("flow.start", FLOW)).result).toEqual({ status: "cancelled" });
    expect((await request("flow.start", { flow: "flow.missing" })).error?.code).toBe("permission_denied");
    expect((await request("flow.complete", { output: { state: "ok" } })).result).toBeNull();
    expect((await request("flow.complete", {})).error?.code).toBe("permission_denied");
    expect((await request("ui.navigate", { pluginId: "@funds", page: "page.home" })).result).toBeNull();
    expect((await request("ui.navigate", { pluginId: "@missing", page: "page.home" })).error?.code).toBe("permission_denied");

    await request("events.subscribe", { topics: ["flow.result"] });
    await request("events.subscribe", { topics: ["flow.result"] });
    const results = postMessage.mock.calls.map(([message]) => message).filter((message) => message.event === "flow.result");
    expect(results).toHaveLength(1);
    expect(results[0].payload).toEqual({ status: "cancelled" });

    expect((await request("ui.viewProtected", { fileId: FILE, upload: "front" })).result).toBeNull();
    expect(alert).toHaveBeenCalledWith("Simulated protected image viewer");
    expect((await request("ui.viewProtected", { fileId: "missing", upload: "front" })).error?.code).toBe("permission_denied");
    expect((await request("ui.viewProtected", { fileId: FILE })).error?.code).toBe("invalid_params");
    expect((await request("ui.viewProtected", { fileId: FILE, upload: "missing" })).error?.code).toBe("permission_denied");
    expect((await request("ui.viewProtected", { fileId: FILE, upload: "ordinary" })).error?.code).toBe("permission_denied");
    expect((await request("ui.viewProtected", { fileId: "private-pdf", upload: "front" })).error?.code).toBe("unavailable");
    expect((await request("media.read", { fileId: FILE })).error?.code).toBe("not_found");
  } finally {
    await window.happyDOM.close();
  }
});

it("advertises only supported and granted methods for this opening", async () => {
  const supported = await host({ flowEntry: true, sealedKinds: ["pin"] });
  try {
    expect(supported.hello.methods).toEqual(expect.arrayContaining([
      "host.hello", "sealed.run", "ui.viewProtected", "flow.start", "flow.complete", "host.capability",
    ]));
    expect(supported.hello.methods).not.toContain("plugin.http");
    expect(supported.hello.sealedKinds).toEqual(["pin"]);
  } finally {
    await supported.window.happyDOM.close();
  }

  const unsupported = await host({
    flowEntry: true,
    hostMethods: Object.keys(methods.methods).filter((method) =>
      !["sealed.run", "ui.viewProtected", "flow.start", "flow.complete"].includes(method)),
  });
  try {
    for (const method of ["sealed.run", "ui.viewProtected", "flow.start", "flow.complete"]) {
      expect(unsupported.hello.methods).not.toContain(method);
    }
    expect(unsupported.hello.methods).toContain("media.read");
    expect(unsupported.hello.sealedKinds).toEqual([]);
    const sealed = { operation: OPERATION, input: {}, commandId: "request-1" };
    expect((await unsupported.request("sealed.run", sealed)).error?.code).toBe("unavailable");
    expect((await unsupported.request("ui.viewProtected", { fileId: FILE, upload: "front" })).error?.code).toBe("unavailable");
    expect((await unsupported.request("flow.start", FLOW)).error?.code).toBe("unavailable");
    expect((await unsupported.request("flow.complete", {})).error?.code).toBe("unavailable");
  } finally {
    await unsupported.window.happyDOM.close();
  }

  const restricted = await host({ approvedPermissions: ["plugin.http"], sealedKinds: ["password"] });
  try {
    expect(restricted.hello.sealedKinds).toEqual(["password"]);
    for (const method of ["sealed.run", "ui.viewProtected", "flow.start", "flow.complete"]) {
      expect(restricted.hello.methods).not.toContain(method);
    }
    expect((await restricted.request("ui.viewProtected", { fileId: FILE, upload: "front" })).error?.code).toBe("permission_denied");
    expect((await restricted.request("sealed.run", { operation: OPERATION, input: {}, commandId: "request-1" })).error?.code)
      .toBe("unavailable");
  } finally {
    await restricted.window.happyDOM.close();
  }
});

it("returns operation data for reauthentication and a protected file reference for page capture", async () => {
  const { window, request, mock } = await host();
  try {
    const reauthenticate = { name: "reauthenticate", params: REAUTH };
    const capture = { name: "documentCapture", params: { upload: "front" } };
    expect((await request("host.capability", reauthenticate)).result).toEqual({ data: { verified: true } });
    expect((await request("host.capability", capture)).result).toEqual(CAPTURED);
    expect(mock).toHaveBeenCalledWith("host.capability", reauthenticate);
    expect(mock).toHaveBeenCalledWith("host.capability", capture);

    expect((await request("host.capability", { name: "reauthenticate", params: { upload: "front" } })).error?.code)
      .toBe("invalid_params");
    expect((await request("host.capability", { ...reauthenticate, params: { ...REAUTH, completeOperation: OPERATION } })).error?.code)
      .toBe("permission_denied");
    const presentation = window.document.querySelector<HTMLSelectElement>("select#presentation")!;
    presentation.value = "detail";
    presentation.dispatchEvent(new window.Event("change"));
    const detail = (await request("host.hello", {})).result as HelloResult;
    expect(detail.capabilities).not.toContain("documentCapture");
    expect(detail.capabilities).toContain("reauthenticate");
    expect((await request("host.capability", capture)).error?.code).toBe("permission_denied");
    expect((await request("host.capability", reauthenticate)).result).toEqual({ data: { verified: true } });
  } finally {
    await window.happyDOM.close();
  }
});

it("refuses mock capability replies with the other capability's shape", async () => {
  const { window, request } = await host({}, {
    reauthenticate: CAPTURED,
    documentCapture: { data: { verified: true } },
  });
  try {
    expect((await request("host.capability", { name: "reauthenticate", params: REAUTH })).error?.code)
      .toBe("internal");
    expect((await request("host.capability", { name: "documentCapture", params: { upload: "front" } })).error?.code)
      .toBe("internal");
  } finally {
    await window.happyDOM.close();
  }
});

it("advertises and dispatches only protocol capabilities even with untyped configuration", async () => {
  const unknown = "undeclaredCapability";
  const { window, hello, request, mock } = await host({
    bundle: {
      id: "test", bridge: 1, operations: [], flows: [], uploads: UPLOADS, permissions: [],
      capabilities: ["documentCapture", unknown], locales: [],
    },
  });
  try {
    expect(hello.capabilities).toEqual(["documentCapture"]);
    expect((await request("host.capability", { name: "documentCapture", params: { upload: "front" } })).result)
      .toEqual(CAPTURED);
    expect((await request("host.capability", { name: unknown })).error?.code).toBe("invalid_params");
    expect(mock).not.toHaveBeenCalledWith("host.capability", { name: unknown });
  } finally {
    await window.happyDOM.close();
  }
});

it("routes actual plugin HTTP requests through the manifest and simulates host faults", async () => {
  const root = mkdtempSync(join(tmpdir(), "flare-http-host-"));
  const method = "plugin.http";
  const operation = "plugin.example.edit";
  const oldParameter = "plugin.example.legacy_parameter";
  const save = (file: string, value: unknown) => writeFileSync(join(root, file), JSON.stringify(value));
  save("bundle.json", { id: "test", operations: [operation, oldParameter], permissions: [method] });
  save("manifest.json", {
    pluginId: "plugin.example",
    capabilities: [{ id: "plugin.example", operations: [
      { id: "edit", http: { method: "PATCH", path: "/orders/{orderId}", maxBodyBytes: 160 } },
      { id: "hidden", http: { method: "GET", path: "/hidden" } },
      { id: "legacy_parameter", http: { method: "GET", path: "/legacy/{order_id}" } },
    ] }],
    errors: [
      { code: "plugin.example.conflict", status: 409, messages: { en: "Order changed", "zh-CN": "订单已变更" }, retryable: true },
      { code: "plugin.plugin.example.conflict", status: 409, messages: { en: "Invalid prefix" }, retryable: false },
    ],
  });
  writeFileSync(join(root, "dev-mocks.mjs"), `export default { http: {
    "${operation}": async (input, context) => {
      if (input.version === 0) throw { code: "plugin.example.conflict" };
      if (input.version === 2) throw { code: "plugin.plugin.example.conflict" };
      return { input, context };
    }
  } };`);
  const server = await createServer({
    root, configFile: false, logLevel: "silent", server: { host: "127.0.0.1", port: 0 },
    plugins: [flareDevHost({ pluginManifest: "manifest.json" })],
  });
  try {
    await server.listen();
    const address = server.httpServer?.address();
    if (!address || typeof address === "string") throw new Error("expected a local mock server");
    const url = `http://127.0.0.1:${address.port}/__flare/call`;
    const params = { method: "PATCH", path: "/orders/%E4%B8%AD", body: { version: 1, title: "new" }, idempotencyKey: "edit-order" };
    async function call(fields: Record<string, unknown> = {}) {
      const response = await fetch(url, {
        method: "POST",
        body: JSON.stringify({ method, params, commandId: "command-1", locale: "en-US", ...fields }),
      });
      expect(response.ok).toBe(true);
      return response.json();
    }
    await expect(call()).resolves.toEqual({ result: { status: 200, body: {
      input: { orderId: "中", version: 1, title: "new" },
      context: { method: "PATCH", commandId: "command-1", idempotencyKey: "edit-order" },
    } } });
    await expect(call({ params: { ...params, body: { version: 0, title: "new" } } })).resolves.toEqual({
      error: { status: 409, code: "plugin.example.conflict", message: "Order changed", retryable: true },
    });
    await expect(call({ params: { ...params, body: { version: 2, title: "new" } } })).resolves.toMatchObject({
      error: { status: 502, code: "operation_failed" },
    });
    await expect(call({ params: { method: "GET", path: "/legacy/order-1" }, commandId: null })).resolves.toMatchObject({
      error: { status: 404, code: "not_found" },
    });
    await expect(call({ params: { method: "GET", path: "/hidden" }, commandId: null })).resolves.toMatchObject({
      error: { status: 404, code: "not_found" },
    });
    await expect(call({ params: { ...params, body: { orderId: "spoof" } } })).resolves.toMatchObject({
      error: { status: 400, code: "invalid_params" },
    });
    await expect(call({ params: { ...params, body: { title: "x".repeat(160) } } })).resolves.toMatchObject({
      error: { status: 413, code: "payload_too_large" },
    });
    for (const [fault, status] of [["offline", 503], ["timeout", 504], ["unauthenticated", 401], ["revoked", 403]]) {
      await expect(call({ fault })).resolves.toMatchObject({ error: { status, code: fault } });
    }
  } finally {
    await server.close();
    rmSync(root, { recursive: true, force: true });
  }
});
