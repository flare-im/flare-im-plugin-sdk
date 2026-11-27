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
} from "@flare-im/plugin-web-sdk";

const HELLO: HelloResult = {
  bridge: 1,
  pluginId: "acme.board",
  version: "1.0.0",
  contributionId: "acme.board.page",
  route: "/",
  locale: "en",
  theme: { mode: "dark", tokens: {} },
  presentation: "page",
  permissions: ["plugin.query", "plugin.command"],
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
    expect(client.theme?.mode).toBe("dark");
    expect(client.locale).toBe("en");
    expect(client.can("plugin.query")).toBe(true);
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
  it("uses one bridge for camera, microphone and pickers", async () => {
    const { client, host } = await connected();
    for (const [method, name] of [
      ["takePhoto", "camera"], ["recordAudio", "microphone"], ["pickImage", "selectImage"], ["pickFile", "selectFile"],
    ] as const) {
      const pending = client.device[method]("receipt");
      const request = host.last("host.capability");
      expect(request.params).toEqual({ name, params: { into: "receipt" } });
      host.reply(request.id!, { fileId: "private-1" });
      await expect(pending).resolves.toEqual({ fileId: "private-1" });
    }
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
    const result = client.plugin.query<{ open: number }>("task.dashboard.get", { range: "week" });
    const sent = host.last("plugin.query");
    expect(sent.params).toEqual({ operation: "task.dashboard.get", input: { range: "week" } });
    host.reply(sent.id!, { data: { open: 3 } });
    await expect(result).resolves.toEqual({ open: 3 });
  });

  it("returns the command id the host logged", async () => {
    const { host, client } = await connected();
    const result = client.plugin.command("task.reschedule", { id: "t1" });
    host.reply(host.last("plugin.command").id!, { data: { ok: true }, commandId: "cmd-1" });
    await expect(result).resolves.toEqual({ data: { ok: true }, commandId: "cmd-1" });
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

  it("maps error responses to typed errors", async () => {
    const { host, client } = await connected();
    const result = client.plugin.query("task.secret");
    host.fail(host.last("plugin.query").id!, { code: "permission_denied", messageKey: "plugin.bridge.permissionDenied" });
    const error = (await result.catch((e: unknown) => e)) as FlareBridgeError;
    expect(error).toBeInstanceOf(FlareBridgeError);
    expect(error.code).toBe("permission_denied");
    expect(error.messageKey).toBe("plugin.bridge.permissionDenied");
    expect(error.retryable).toBe(false);
    expect(error.method).toBe("plugin.query");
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
    await expect(client.plugin.query("x", { blob: "a".repeat(MAX_BRIDGE_ENVELOPE_BYTES) })).rejects.toMatchObject({ code: "payload_too_large" });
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
    const result = client.plugin.query("x", {}, { signal: controller.signal });
    controller.abort();
    await expect(result).rejects.toMatchObject({ code: "cancelled" });
  });

  it("fails what is waiting with cancelled on close", async () => {
    const { client } = await connected();
    const result = client.plugin.query("x");
    client.close();
    await expect(result).rejects.toMatchObject({ code: "cancelled" });
    await expect(client.plugin.query("y")).rejects.toMatchObject({ code: "cancelled" });
  });

  it("keeps at most four operations in flight and queues the rest", async () => {
    const { host, client } = await connected();
    const results = Array.from({ length: BRIDGE_CONCURRENT_OPERATIONS + 2 }, (_, i) => client.plugin.query(`op${i}`));
    expect(host.sent.filter((e) => e.method === "plugin.query")).toHaveLength(BRIDGE_CONCURRENT_OPERATIONS);
    // Non-operations are not held back.
    const title = client.ui.setTitle("t");
    const titleRequest = host.last("ui.setTitle");
    expect(titleRequest).toBeDefined();
    host.reply(titleRequest.id!, null);
    await title;
    const first = host.sent.find((e) => e.method === "plugin.query")!;
    host.reply(first.id!, { data: 1 });
    await results[0];
    expect(host.sent.filter((e) => e.method === "plugin.query")).toHaveLength(BRIDGE_CONCURRENT_OPERATIONS + 1);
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
