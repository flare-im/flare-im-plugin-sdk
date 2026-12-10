import { PluginHttpError } from "../src/api";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import {
  BRIDGE_CONCURRENT_OPERATIONS,
  FlareBridgeClient,
  FlareBridgeError,
  MAX_BRIDGE_ENVELOPE_BYTES,
  MAX_BRIDGE_MEDIA_BYTES,
  connect,
  detectTransport,
  errorFromWire,
  isBridgeError,
  mediaBlob,
  type BridgeEnvelope,
  type BridgeTransport,
  type HelloResult,
} from "@flareim/plugin-sdk-web";

const HELLO: HelloResult = {
  bridge: 1,
  pluginId: "acme.board",
  version: "1.0.0",
  contributionId: "acme.board.page",
  route: "/",
  locale: "en",
  theme: { mode: "dark", tokens: {} },
  presentation: "page",
  permissions: ["plugin.http"],
  methods: ["host.hello", "plugin.http", "plugin.batch", "sealed.run"],
  sealedKinds: ["pin"],
};

/** A host that records requests and answers when the test says so. */
class FakeHost implements BridgeTransport {
  readonly kind = "test";
  sent: BridgeEnvelope[] = [];
  private receive?: (envelope: unknown) => void;
  autoHello = true;

  send(envelope: BridgeEnvelope) {
    this.sent.push(envelope);
    if (this.autoHello && envelope.method === "host.hello") {
      queueMicrotask(() => this.reply(envelope.id!, HELLO));
    }
  }
  listen(receive: (envelope: unknown) => void) {
    this.receive = receive;
    return () => (this.receive = undefined);
  }
  reply(id: string, result: unknown) {
    this.receive?.({ bridge: 1, id, type: "response", result });
  }
  fail(id: string, error: unknown) {
    this.receive?.({ bridge: 1, id, type: "response", error });
  }
  event(event: string, payload: unknown) {
    this.receive?.({ bridge: 1, type: "event", event, payload });
  }
  last(method: string) {
    return [...this.sent].reverse().find((e) => e.method === method)!;
  }
}

async function connected(host = new FakeHost()) {
  const client = await connect({ transport: host, applyToDocument: false });
  return { host, client };
}

describe("handshake", () => {
  it("sends host.hello first and keeps the context", async () => {
    const { host, client } = await connected();
    expect(host.sent[0].method).toBe("host.hello");
    expect(host.sent[0].type).toBe("request");
    expect(host.sent[0].bridge).toBe(1);
    expect(client.context.pluginId).toBe("acme.board");
    expect(client.context.methods).toContain("sealed.run");
    expect(client.context.sealedKinds).toEqual(["pin"]);
    expect(client.theme?.mode).toBe("dark");
    expect(client.locale).toBe("en");
    expect(client.can("plugin.http")).toBe(true);
    expect(client.can("storage")).toBe(false);
  });

  it("refuses requests before the handshake with not_ready, without sending", async () => {
    const host = new FakeHost();
    const client = new FlareBridgeClient(host, { applyToDocument: false });
    await expect(client.request("ui.setTitle", { title: "x" })).rejects.toMatchObject({ code: "not_ready" });
    expect(host.sent).toHaveLength(0);
  });

  it("fails with unavailable outside any host", async () => {
    await expect(connect({ transport: undefined, applyToDocument: false })).rejects.toMatchObject({ code: "unavailable" });
  });

  it("times out a host that never answers the handshake", async () => {
    vi.useFakeTimers();
    const host = new FakeHost();
    host.autoHello = false;
    const pending = connect({ transport: host, helloTimeoutMs: 1000, applyToDocument: false });
    const assertion = expect(pending).rejects.toMatchObject({ code: "timeout" });
    await vi.advanceTimersByTimeAsync(1001);
    await assertion;
    vi.useRealTimers();
  });
});

describe("device", () => {
  it("uses one bridge for camera and pickers", async () => {
    const { client, host } = await connected();
    for (const [method, name] of [
      ["takePhoto", "camera"], ["pickImage", "selectImage"], ["pickFile", "selectFile"],
    ] as const) {
      const pending = client.device[method]("receipt");
      const request = host.last("host.capability");
      expect(request.params).toEqual({ name, params: { upload: "receipt" } });
      host.reply(request.id!, { fileId: "private-1", contentType: "image/jpeg", size: 4 });
      await expect(pending).resolves.toEqual({ fileId: "private-1", contentType: "image/jpeg", size: 4 });
    }
  });

  it("sends typed reauthentication and document capture parameters on the shared capability method", async () => {
    const { client, host } = await connected();
    const input = {
      action: "reset", challengeOperation: "plugin.example.code.challenge",
      completeOperation: "plugin.example.code.complete", expectedRevision: "1", purpose: "securityCode",
    };
    const reauth = client.host.capability("reauthenticate", input);
    let request = host.last("host.capability");
    expect(request.params).toEqual({ name: "reauthenticate", params: input });
    host.reply(request.id!, { data: { verified: true } });
    await expect(reauth).resolves.toEqual({ data: { verified: true } });

    const capture = client.host.capability("documentCapture", { upload: "front" });
    request = host.last("host.capability");
    expect(request.params).toEqual({ name: "documentCapture", params: { upload: "front" } });
    host.reply(request.id!, { fileId: "private-1", contentType: "image/jpeg", size: 4 });
    await expect(capture).resolves.toEqual({ fileId: "private-1", contentType: "image/jpeg", size: 4 });
    client.close();
  });

  it("returns a single location with coarse precision by default", async () => {
    const { client, host } = await connected();
    const result = client.device.getLocation();
    const request = host.last("host.capability");
    expect(request.params).toEqual({ name: "locationOnce", params: { precision: "coarse" } });
    host.reply(request.id!, { location: { latitude: 31.23, longitude: 121.47 } });
    await expect(result).resolves.toEqual({ latitude: 31.23, longitude: 121.47 });
  });

  it("returns one QR result and preserves cancellation", async () => {
    const { client, host } = await connected();
    const result = client.device.scanCode();
    const request = host.last("host.capability");
    expect(request.params).toEqual({ name: "scanCode" });
    host.reply(request.id!, { text: "VISITOR-42", format: "qr" });
    await expect(result).resolves.toEqual({ text: "VISITOR-42", format: "qr" });
    const cancelled = client.device.scanCode();
    host.fail(host.last("host.capability").id!, { code: "cancelled" });
    await expect(cancelled).rejects.toMatchObject({ code: "cancelled" });
  });
});

describe("plugin bridge extensions", () => {
  it("sends sealed parameters and preserves offline and unknown outcome errors", async () => {
    const { client, host } = await connected();
    const params = { operation: "plugin.example.verify", input: { request: "test" }, commandId: "verify-1" };
    const pending = client.sealed.run<{ verified: boolean }>(params);
    expect(host.last("sealed.run").params).toEqual(params);
    host.reply(host.last("sealed.run").id!, { data: { verified: true }, commandId: "verify-1" });
    const outcome = await pending;
    expect(outcome.data.verified).toBe(true);
    expect(outcome.commandId).toBe("verify-1");
    for (const code of ["offline", "outcome_unknown"] as const) {
      const rejected = client.sealed.run(params);
      host.fail(host.last("sealed.run").id!, { code });
      await expect(rejected).rejects.toMatchObject({ code, retryable: false });
    }
    expect(host.sent.filter((entry) => entry.method === "sealed.run")).toHaveLength(3);
    client.close();
  });

  it("types flow start, completion and recovered result events", async () => {
    const { client, host } = await connected();
    const pending = client.flow.start({ pluginId: "@funds", flow: "flow.pay", input: { order: "test" } });
    expect(host.last("flow.start").params).toEqual({ pluginId: "@funds", flow: "flow.pay", input: { order: "test" } });
    host.reply(host.last("flow.start").id!, { status: "completed", output: { status: "paid" } });
    expect((await pending).status).toBe("completed");
    const complete = client.flow.complete({ status: "verified" });
    expect(host.last("flow.complete").params).toEqual({ output: { status: "verified" } });
    host.reply(host.last("flow.complete").id!, null);
    await expect(complete).resolves.toBeUndefined();
    const denied = client.flow.complete();
    host.fail(host.last("flow.complete").id!, { code: "permission_denied" });
    await expect(denied).rejects.toMatchObject({ code: "permission_denied" });

    const status = vi.fn();
    const off = client.on("flow.result", (result) => status(result.status));
    expect(host.last("events.subscribe").params).toEqual({ topics: ["flow.result"] });
    host.reply(host.last("events.subscribe").id!, null);
    host.event("flow.result", { status: "cancelled" });
    expect(status).toHaveBeenCalledWith("cancelled");
    off();
    host.event("flow.result", { status: "completed" });
    expect(status).toHaveBeenCalledTimes(1);
    client.close();
  });

  it("opens the host protected viewer and routes to an alias page", async () => {
    const { client, host } = await connected();
    const view = client.ui.viewProtected({ fileId: "private-1", upload: "front" });
    expect(host.last("ui.viewProtected").params).toEqual({ fileId: "private-1", upload: "front" });
    host.reply(host.last("ui.viewProtected").id!, null);
    await expect(view).resolves.toBeUndefined();
    const denied = client.ui.viewProtected({ fileId: "private-2", upload: "front" });
    host.fail(host.last("ui.viewProtected").id!, { code: "permission_denied" });
    await expect(denied).rejects.toMatchObject({ code: "permission_denied" });

    const pdf = client.ui.viewProtected({ fileId: "private-pdf", upload: "front" });
    host.fail(host.last("ui.viewProtected").id!, { code: "unavailable" });
    await expect(pdf).rejects.toMatchObject({ code: "unavailable" });

    const navigate = client.ui.navigate({ pluginId: "@funds", page: "page.home" });
    expect(host.last("ui.navigate").params).toEqual({ pluginId: "@funds", page: "page.home" });
    host.reply(host.last("ui.navigate").id!, null);
    await expect(navigate).resolves.toBeUndefined();
    await expect(client.ui.navigate({ pluginId: "@funds", bundleRoute: "/" })).rejects.toMatchObject({ code: "invalid_params" });
    client.close();
  });
});

describe("requests", () => {
  beforeEach(() => vi.useFakeTimers());
  afterEach(() => vi.useRealTimers());

  it("gives every request its own id within the protocol's alphabet", async () => {
    const { host, client } = await connected();
    void client.ui.setTitle("a");
    void client.ui.setTitle("b");
    const ids = host.sent.map((e) => e.id!);
    expect(new Set(ids).size).toBe(ids.length);
    for (const id of ids) expect(id).toMatch(/^[A-Za-z0-9_.:-]{1,64}$/);
  });

  it("resolves a query with the operation's data", async () => {
    const { host, client } = await connected();
    const result = client.api.get<{ open: number }>("/tasks", { query: { range: "week" } });
    const sent = host.last("plugin.http");
    expect(sent.params).toEqual({ method: "GET", path: "/tasks", query: { range: "week" } });
    expect(sent.commandId).toBeUndefined();
    host.reply(sent.id!, { status: 200, body: { open: 3 } });
    await expect(result).resolves.toEqual({ open: 3 });
  });

  it("decodes a batch in request order and exposes item errors by code", async () => {
    const { host, client } = await connected();
    const first = { path: "/tasks", query: { limit: 5 } };
    const second = { path: "/status" };
    const result = client.api.batch([first, second]);
    const sent = host.last("plugin.batch");
    expect(sent.params).toEqual({ requests: [first, second] });
    host.reply(sent.id!, { results: [{ result: { status: 200, body: [] } }, { result: { status: 200, body: { live: true } } }] });
    await expect(result).resolves.toEqual([[], { live: true }]);
    const failing = client.api.batch([first]);
    host.reply(host.last("plugin.batch").id!, { results: [{ error: { status: 503, code: "offline", message: "Offline", retryable: false } }] });
    await expect(failing).rejects.toBeInstanceOf(PluginHttpError);
    await expect(failing).rejects.toMatchObject({ code: "offline" });
  });

  it("generates a sealed command ID and returns it on unknown outcome", async () => {
    const { client, host } = await connected();
    const pending = client.sealed.run({ operation: "acme.board.confirm", input: { orderId: "o1" } });
    const sent = host.last("sealed.run");
    const params = sent.params as { commandId: string };
    expect(params.commandId).toMatch(/^[A-Za-z0-9_.:-]{1,64}$/);
    host.fail(sent.id!, { code: "outcome_unknown" });
    await expect(pending).rejects.toMatchObject({ code: "outcome_unknown", commandId: params.commandId });
    expect(host.sent.filter(request => request.method === "sealed.run")).toHaveLength(1);
  });

  it("owns command identity while the host recovers the session", async () => {
    const { host, client } = await connected();
    const result = client.api.patch("/tasks/t1", { body: { due: 2 }, idempotencyKey: "move-t1" });
    const sent = host.last("plugin.http");
    expect(sent.commandId).toBeTruthy();
    expect(sent.params).toEqual({ method: "PATCH", path: "/tasks/t1", body: { due: 2 }, idempotencyKey: "move-t1" });
    await vi.advanceTimersByTimeAsync(60_000);
    expect(host.sent.filter((request) => request.method === "plugin.http")).toEqual([sent]);
    host.reply(sent.id!, { status: 200, body: { ok: true } });
    await expect(result).resolves.toEqual({ ok: true });

    const next = client.api.delete("/tasks/t2");
    expect(host.last("plugin.http").commandId).not.toBe(sent.commandId);
    host.reply(host.last("plugin.http").id!, { status: 204, body: null });
    await expect(next).resolves.toBeNull();
  });

  it("retries a transport timeout with the original command id and input", async () => {
    const { host, client } = await connected();
    const body = { title: "original" };
    const result = client.api.put("/orders/o1", { body, idempotencyKey: "edit" }, { timeoutMs: 100 });
    const first = host.last("plugin.http");
    body.title = "mutated";
    await vi.advanceTimersByTimeAsync(101);
    const second = host.last("plugin.http");
    expect(second.id).not.toBe(first.id);
    expect(second.commandId).toBe(first.commandId);
    expect(second.params).toEqual({ method: "PUT", path: "/orders/o1", body: { title: "original" }, idempotencyKey: "edit" });
    host.reply(first.id!, { status: 200, body: { stale: true } });
    host.reply(second.id!, { status: 200, body: { updated: true } });
    await expect(result).resolves.toEqual({ updated: true });
  });

  it("times out with a retryable timeout error and drops the late answer", async () => {
    const { host, client } = await connected();
    const result = client.request("ui.setTitle", { title: "x" }, { timeoutMs: 500 });
    const id = host.last("ui.setTitle").id!;
    const assertion = expect(result).rejects.toSatisfy(
      (e: unknown) => isBridgeError(e, "timeout") && (e as FlareBridgeError).retryable && e.messageKey === "plugin.bridge.timeout",
    );
    await vi.advanceTimersByTimeAsync(501);
    await assertion;
    expect(() => host.reply(id, null)).not.toThrow();
  });

  it("does not time out methods that wait on the viewer", async () => {
    const { host, client } = await connected();
    let settled = false;
    const result = client.ui.confirm({ title: "Delete?", destructive: true }).finally(() => (settled = true));
    await vi.advanceTimersByTimeAsync(10 * 60_000);
    expect(settled).toBe(false);
    host.reply(host.last("ui.confirm").id!, { confirmed: true });
    await expect(result).resolves.toBe(true);
  });

  it("maps HTTP and session failure responses to typed errors", async () => {
    const { host, client } = await connected();
    const result = client.api.get("/secret");
    host.fail(host.last("plugin.http").id!, { status: 409, code: "plugin.task.locked", message: "Locked", retryable: true });
    const error: unknown = await result.catch((error: unknown) => error);
    expect(error).toBeInstanceOf(PluginHttpError);
    expect(error).toMatchObject({ status: 409, code: "plugin.task.locked", message: "Locked", retryable: true });

    const pending = client.api.head("/secret");
    host.fail(host.last("plugin.http").id!, { code: "unauthenticated", messageKey: "plugin.bridge.unauthenticated" });
    await expect(pending).rejects.toMatchObject({ status: 401, code: "unauthenticated", retryable: false });
  });

  it("keeps the plugin code of operation_failed only, and only a plain one", () => {
    expect(errorFromWire({ code: "operation_failed", pluginCode: "task.locked" }).pluginCode).toBe("task.locked");
    expect(errorFromWire({ code: "operation_failed", pluginCode: "stack trace: at x" }).pluginCode).toBeUndefined();
    expect(errorFromWire({ code: "not_found", pluginCode: "task.locked" }).pluginCode).toBeUndefined();
    expect(errorFromWire({ code: "something_new" }).code).toBe("internal");
    expect(errorFromWire(undefined).code).toBe("internal");
    expect(errorFromWire({ code: "rate_limited" }).retryable).toBe(true);
  });

  it("refuses an envelope over 64 KiB without sending it", async () => {
    const { host, client } = await connected();
    const before = host.sent.length;
    await expect(client.ui.setTitle("a".repeat(MAX_BRIDGE_ENVELOPE_BYTES))).rejects.toMatchObject({ code: "payload_too_large" });
    expect(host.sent.length).toBe(before);
  });

  it("refuses non-https external links locally", async () => {
    const { host, client } = await connected();
    for (const url of ["http://example.com", "javascript:alert(1)", "https://user:pw@example.com", "https://exa mple.com"]) {
      await expect(client.ui.openExternal(url)).rejects.toMatchObject({ code: "invalid_params" });
    }
    expect(host.sent.some((e) => e.method === "ui.openExternal")).toBe(false);
    void client.ui.openExternal("https://docs.example.com/help");
    expect(host.last("ui.openExternal").params).toEqual({ url: "https://docs.example.com/help" });
  });

  it("refuses ui.navigate without exactly one target", async () => {
    const { client } = await connected();
    await expect(client.ui.navigate({})).rejects.toMatchObject({ code: "invalid_params" });
    await expect(client.ui.navigate({ page: "a", bundleRoute: "/b" })).rejects.toMatchObject({ code: "invalid_params" });
  });

  it("cancels on abort", async () => {
    const { client } = await connected();
    const controller = new AbortController();
    const result = client.request("plugin.http", { method: "GET", path: "/x" }, { signal: controller.signal });
    controller.abort();
    await expect(result).rejects.toMatchObject({ code: "cancelled" });
  });

  it("fails what is waiting with cancelled on close", async () => {
    const { client } = await connected();
    const result = client.api.get("/x");
    client.close();
    await expect(result).rejects.toMatchObject({ code: "cancelled" });
    await expect(client.api.get("/y")).rejects.toMatchObject({ code: "cancelled" });
  });

  it("keeps at most four operations in flight and queues the rest", async () => {
    const { host, client } = await connected();
    const results = Array.from({ length: BRIDGE_CONCURRENT_OPERATIONS + 2 }, (_, i) => client.api.get(`/op${i}`));
    expect(host.sent.filter((e) => e.method === "plugin.http")).toHaveLength(BRIDGE_CONCURRENT_OPERATIONS);
    // Non-operations are not held back.
    const title = client.ui.setTitle("t");
    const titleRequest = host.last("ui.setTitle");
    expect(titleRequest).toBeDefined();
    host.reply(titleRequest.id!, null);
    await title;
    const first = host.sent.find((e) => e.method === "plugin.http")!;
    host.reply(first.id!, { status: 200, body: 1 });
    await results[0];
    expect(host.sent.filter((e) => e.method === "plugin.http")).toHaveLength(BRIDGE_CONCURRENT_OPERATIONS + 1);
    client.close();
    await Promise.allSettled(results);
  });

  it("fails with unavailable when the channel throws", async () => {
    const host = new FakeHost();
    const { client } = await connected(host);
    host.send = () => {
      throw new Error("gone");
    };
    await expect(client.ui.setTitle("x")).rejects.toMatchObject({ code: "unavailable" });
  });
});

describe("media.read", () => {
  it("turns the host's data: address into a blob: address of the same bytes", async () => {
    const read = mediaBlob({ url: "data:image/png;base64,iVBORw0K", contentType: "image/png", size: 6 });
    expect(read.url.startsWith("blob:")).toBe(true);
    expect(read.contentType).toBe("image/png");
    expect(read.size).toBe(6);
    URL.revokeObjectURL(read.url);
  });

  it("passes a blob: address through and refuses anything else", () => {
    expect(mediaBlob({ url: "blob:null/1" }).url).toBe("blob:null/1");
    expect(() => mediaBlob({ url: "https://example.com/a.png" })).toThrow(FlareBridgeError);
    expect(() => mediaBlob({ url: "data:image/png,plain" })).toThrow(FlareBridgeError);
    expect(() => mediaBlob(null)).toThrow(FlareBridgeError);
  });

  it("refuses an answer over the bound before decoding it", () => {
    const big = "data:application/octet-stream;base64," + "A".repeat(Math.ceil(MAX_BRIDGE_MEDIA_BYTES / 3) * 4 + 1024);
    try {
      mediaBlob({ url: big });
      throw new Error("accepted");
    } catch (error) {
      expect((error as FlareBridgeError).code).toBe("payload_too_large");
    }
  });
});

describe("events", () => {
  it("subscribes once per topic and delivers payloads", async () => {
    const { host, client } = await connected();
    const seen: unknown[] = [];
    client.on("visibility.changed", (p) => seen.push(p));
    client.on("visibility.changed", (p) => seen.push(p));
    const subscribes = host.sent.filter((e) => e.method === "events.subscribe");
    expect(subscribes).toHaveLength(1);
    expect(subscribes[0].params).toEqual({ topics: ["visibility.changed"] });
    host.event("visibility.changed", { visible: false });
    expect(seen).toEqual([{ visible: false }, { visible: false }]);
  });

  it("delivers lifecycle.revoked without subscribing", async () => {
    const { host, client } = await connected();
    const reasons: string[] = [];
    client.on("lifecycle.revoked", ({ reason }) => reasons.push(reason));
    expect(host.sent.some((e) => e.method === "events.subscribe")).toBe(false);
    host.event("lifecycle.revoked", { reason: "withdrawn" });
    expect(reasons).toEqual(["withdrawn"]);
  });

  it("follows theme and locale changes", async () => {
    const { host, client } = await connected();
    host.event("theme.changed", { mode: "light", tokens: {} });
    host.event("locale.changed", { locale: "zh-CN" });
    expect(client.theme?.mode).toBe("light");
    expect(client.locale).toBe("zh-CN");
  });

  it("ignores what is not an envelope", async () => {
    const { host, client } = await connected();
    const receive = (host as unknown as { receive: (e: unknown) => void }).receive;
    expect(() => {
      receive("nonsense");
      receive({ type: "response", id: "x" });
      receive(null);
    }).not.toThrow();
    expect(client.context.pluginId).toBe("acme.board");
  });
});

describe("transport detection", () => {
  it("reads only messages from the parent frame", () => {
    const listeners: Array<(e: { source: unknown; data: unknown }) => void> = [];
    const parent = { postMessage: vi.fn() };
    const win = {
      parent,
      addEventListener: (_: string, l: (e: { source: unknown; data: unknown }) => void) => listeners.push(l),
      removeEventListener: () => {},
    };
    const transport = detectTransport(win)!;
    expect(transport.kind).toBe("frame");
    const received: unknown[] = [];
    transport.listen((e) => received.push(e));
    listeners[0]({ source: {}, data: { bridge: 1 } });
    listeners[0]({ source: parent, data: '{"bridge":1,"type":"event","event":"catalog.changed"}' });
    expect(received).toEqual([{ bridge: 1, type: "event", event: "catalog.changed" }]);
    transport.send({ bridge: 1, type: "request", id: "a", method: "host.hello" });
    expect(parent.postMessage).toHaveBeenCalledWith(expect.objectContaining({ id: "a" }), "*");
  });

  it("prefers the iOS handler, then the Android port", () => {
    const ios = { postMessage: vi.fn(() => Promise.resolve(null)) };
    const port = { postMessage: vi.fn() };
    expect(detectTransport({ parent: null, webkit: { messageHandlers: { flareBridge: ios } }, flareBridge: port })!.kind).toBe("ios");
    const android = detectTransport({ parent: null, flareBridge: port })!;
    expect(android.kind).toBe("android");
    android.send({ bridge: 1, type: "request", id: "a", method: "host.hello" });
    expect(typeof port.postMessage.mock.calls[0][0]).toBe("string");
  });

  it("finds nothing in a top-level page", () => {
    const win: { parent?: unknown } = {};
    win.parent = win;
    expect(detectTransport(win)).toBeUndefined();
  });
});
