// The bridge client: request ids, timeouts, typed errors, the handshake and events.
//
//   const flare = await connect();
//   const board = await flare.api.get<Board>("/boards");
//
// The host (the engine behind it) checks every request: the permission, the operation, the rate
// limit. This client only shapes envelopes, waits for answers and refuses what can never pass,
// so a bundle sees the same error codes either way.
import { createPluginApi, PluginHttpError } from "./api";
import { applyLocale, applyTheme } from "./theme";
import { type BridgeTransport, detectTransport } from "./transport";
import {
  BRIDGE_ERROR_KEYS,
  BRIDGE_METHODS,
  BRIDGE_VERSION,
  type BridgeEnvelope,
  type BridgeErrorCode,
  type BridgeEvent,
  type BridgeEventMap,
  type BridgeMethodMap,
  type BridgeMethodName,
  type BridgeTheme,
  type DiagLevel,
  type HelloResult,
  type HostCapabilityParams,
  type HostCapabilityResult,
  type MediaReadResult,
  type BridgePerson,
  type BridgeScanResult,
  type UiConfirmParams,
  type BridgeUploadResult,
  type UiLocationValue,
  type UiNavigateParams,
  type UiToastKind,
  type UiViewProtectedParams,
} from "./types.gen";

export const SDK_VERSION = "0.1.0";

// Mirrors of the protocol's limits (flare_im_plugin_sdk_protocol::bridge), checked before sending.
export const MAX_BRIDGE_ENVELOPE_BYTES = 64 * 1024;
const MAX_HTTP_ENVELOPE_BYTES = 1024 * 1024 + 2 * MAX_BRIDGE_ENVELOPE_BYTES;
export const BRIDGE_CONCURRENT_OPERATIONS = 4;
export const MAX_BRIDGE_PEOPLE = 50;
export const MAX_BRIDGE_STORAGE_VALUE_BYTES = 64 * 1024;
export const MAX_BRIDGE_SAVED_STATE_BYTES = 64 * 1024;
export const MAX_BRIDGE_CLIPBOARD_BYTES = 16 * 1024;
export const MAX_BRIDGE_MESSAGE_BYTES = 512;
export const MAX_BRIDGE_DIAG_BYTES = 1024;
/** The largest file `media.read` hands a bundle: the bundle file limit (flare_im_plugin_sdk_protocol::bundle). */
export const MAX_BRIDGE_MEDIA_BYTES = 4 * 1024 * 1024;

/** Default wait for an answer. */
export const DEFAULT_TIMEOUT_MS = 15_000;
/** The handshake's wait: a host that does not answer it is not there. */
export const HELLO_TIMEOUT_MS = 10_000;
/** Methods that wait on the viewer never time out on their own (0 = no timeout). */
const METHOD_TIMEOUTS: Partial<Record<BridgeMethodName, number>> = {
  "ui.confirm": 0,
  "ui.openExternal": 0,
  "host.capability": 0,
  "plugin.http": 0, // The host bounds execution and may suspend for session recovery.
  "plugin.batch": 0,
  "sealed.run": 0,
  "flow.start": 0,
  "ui.viewProtected": 0,
};
const RETRYABLE: ReadonlySet<BridgeErrorCode> = new Set<BridgeErrorCode>(["rate_limited", "unavailable", "timeout"]);
const HTTP_BRIDGE_STATUS: Partial<Record<BridgeErrorCode, number>> = {
  invalid_envelope: 400, invalid_params: 400, unauthenticated: 401,
  permission_denied: 403, revoked: 403, not_found: 404, method_not_found: 404,
  payload_too_large: 413, rate_limited: 429, unavailable: 503, offline: 503, timeout: 504,
};
const KNOWN_CODES: ReadonlySet<string> = new Set(Object.keys(BRIDGE_ERROR_KEYS));
const PLUGIN_CODE = /^[A-Za-z0-9_.-]{1,64}$/;

/** A request that failed: a fixed bridge error code, its kit string key, and for `operation_failed` the plugin's own code. */
export class FlareBridgeError extends Error {
  readonly code: BridgeErrorCode;
  readonly messageKey: string;
  readonly pluginCode?: string;
  readonly method?: string;
  readonly commandId?: string;

  constructor(code: BridgeErrorCode, options: { method?: string; pluginCode?: string | null; messageKey?: string; commandId?: string } = {}) {
    super(options.method ? `${options.method}: ${code}` : code);
    this.name = "FlareBridgeError";
    this.code = code;
    this.messageKey = options.messageKey ?? BRIDGE_ERROR_KEYS[code];
    if (options.pluginCode) this.pluginCode = options.pluginCode;
    if (options.method) this.method = options.method;
    if (options.commandId) this.commandId = options.commandId;
  }

  /** Worth trying again later: rate limited, unavailable, timed out. */
  get retryable(): boolean {
    return RETRYABLE.has(this.code);
  }
}

export function isBridgeError(error: unknown, code?: BridgeErrorCode): error is FlareBridgeError {
  return error instanceof FlareBridgeError && (code === undefined || error.code === code);
}

/** The error of a failed response, narrowed to what the protocol allows a bundle to see. */
export function errorFromWire(wire: unknown, method?: string): FlareBridgeError {
  const error = (wire ?? {}) as { code?: unknown; messageKey?: unknown; pluginCode?: unknown };
  const code = typeof error.code === "string" && KNOWN_CODES.has(error.code) ? (error.code as BridgeErrorCode) : "internal";
  const pluginCode =
    code === "operation_failed" && typeof error.pluginCode === "string" && PLUGIN_CODE.test(error.pluginCode)
      ? error.pluginCode
      : undefined;
  return new FlareBridgeError(code, { method, pluginCode });
}

export interface RequestOptions {
  /** Milliseconds; 0 waits for ever. Defaults per method. */
  timeoutMs?: number;
  signal?: AbortSignal;
}

type HostCapabilityArgs<Request> =
  Request extends { name: infer Name; params: infer Params }
    ? [name: Name, params: Params, options?: RequestOptions]
    : Request extends { name: infer Name; params?: infer Params }
      ? [name: Name, params?: Params, options?: RequestOptions]
      : never;

type UploadCapabilityName = "camera" | "selectImage" | "selectFile" | "documentCapture";

export interface ConnectOptions {
  /** Defaults to the host channel of this page ([`detectTransport`]). */
  transport?: BridgeTransport;
  /** Default wait of requests; per call with `RequestOptions.timeoutMs`. */
  timeoutMs?: number;
  helloTimeoutMs?: number;
  /** Write the theme and the language onto the document on the handshake and on changes (default true). */
  applyToDocument?: boolean;
}

type Handler<E extends BridgeEvent> = (payload: BridgeEventMap[E]) => void;

interface Pending {
  method: string;
  resolve(value: unknown): void;
  reject(error: Error): void;
  timer?: ReturnType<typeof setTimeout>;
  abort?: () => void;
  operation: boolean;
}

const encoder = new TextEncoder();
const byteLength = (value: unknown) => encoder.encode(JSON.stringify(value) ?? "").length;

function nonceText(): string {
  const words = globalThis.crypto?.getRandomValues?.(new Uint32Array(4))
    ?? Uint32Array.from({ length: 4 }, () => Math.random() * 2 ** 32);
  return Array.from(words, (word) => word.toString(16).padStart(8, "0")).join("");
}

/** One open bundle's connection to its host. Made by [`connect`]. */
export class FlareBridgeClient {
  private readonly transport: BridgeTransport;
  private readonly defaultTimeout: number;
  private readonly applyToDocument: boolean;
  private readonly pending = new Map<string, Pending>();
  private readonly handlers = new Map<BridgeEvent, Set<(payload: unknown) => void>>();
  private readonly subscribed = new Set<BridgeEvent>();
  private readonly waiting: Array<() => void> = [];
  private readonly prefix = `r${nonceText()}`;
  private counter = 0;
  private running = 0;
  private stop?: () => void;
  private hostBridge: number = BRIDGE_VERSION;
  private closed = false;
  private hello?: HelloResult;
  private currentTheme?: BridgeTheme;
  private currentLocale?: string;

  constructor(transport: BridgeTransport, options: { timeoutMs?: number; applyToDocument?: boolean } = {}) {
    this.transport = transport;
    this.defaultTimeout = options.timeoutMs ?? DEFAULT_TIMEOUT_MS;
    this.applyToDocument = options.applyToDocument ?? true;
    this.stop = transport.listen((envelope) => this.receive(envelope));
  }

  /** The context of this opening, from `host.hello`. */
  get context(): HelloResult {
    if (!this.hello) throw new FlareBridgeError("not_ready");
    return this.hello;
  }
  get theme(): BridgeTheme | undefined {
    return this.currentTheme;
  }
  get locale(): string | undefined {
    return this.currentLocale;
  }
  /** The bridge both sides speak: the lower of this SDK's and the host's. */
  get bridge(): number {
    return this.hostBridge;
  }
  /** Whether the host granted a permission for this opening. */
  can(permission: HelloResult["permissions"][number]): boolean {
    return this.hello?.permissions.includes(permission) ?? false;
  }

  /** The handshake; [`connect`] runs it. Nothing else is answered before it. */
  async handshake(timeoutMs: number = HELLO_TIMEOUT_MS): Promise<HelloResult> {
    const hello = await this.send("host.hello", { sdk: `plugin-web-sdk/${SDK_VERSION}` }, { timeoutMs }, true);
    if (!hello || typeof hello.bridge !== "number" || !hello.theme) throw new FlareBridgeError("invalid_envelope", { method: "host.hello" });
    this.hello = hello;
    this.hostBridge = Math.min(BRIDGE_VERSION, hello.bridge);
    this.setTheme(hello.theme);
    this.setLocale(hello.locale);
    return hello;
  }

  /** Any method by its wire name. The typed helpers below are shorter. */
  request<M extends BridgeMethodName>(
    method: M,
    params: BridgeMethodMap[M]["params"],
    options: RequestOptions = {},
  ): Promise<BridgeMethodMap[M]["result"]> {
    if (method === "host.hello") return Promise.reject(new FlareBridgeError("invalid_params", { method }));
    if (method !== "plugin.http" && method !== "plugin.batch") {
      return this.hello
        ? this.send(method, params, options, false)
        : Promise.reject(new FlareBridgeError("not_ready", { method }));
    }
    return this.requestHttp(method, params, options);
  }

  private async requestHttp<M extends BridgeMethodName>(
    method: M,
    params: BridgeMethodMap[M]["params"],
    options: RequestOptions,
  ): Promise<BridgeMethodMap[M]["result"]> {
    try {
      if (!this.hello) throw new FlareBridgeError("not_ready", { method });
      const input = JSON.parse(JSON.stringify(params)) as BridgeMethodMap[M]["params"];
      const http = input as BridgeMethodMap["plugin.http"]["params"];
      const commandId = method === "plugin.http" && http.method !== "GET" && http.method !== "HEAD"
        ? nonceText() : undefined;
      try {
        return await this.send(method, input, options, false, commandId);
      } catch (error) {
        if (!(error instanceof FlareBridgeError) || !["timeout", "unavailable"].includes(error.code)) throw error;
        return await this.send(method, input, options, false, commandId);
      }
    } catch (error) {
      if (error instanceof PluginHttpError) throw error;
      if (error instanceof FlareBridgeError) {
        throw new PluginHttpError(HTTP_BRIDGE_STATUS[error.code] ?? 500, error.code, error.message, error.retryable);
      }
      throw new PluginHttpError(400, "invalid_params", "Plugin input must be JSON serializable", false);
    }
  }

  private send<M extends BridgeMethodName>(
    method: M,
    params: BridgeMethodMap[M]["params"],
    options: RequestOptions,
    hello: boolean,
    commandId?: string,
  ): Promise<BridgeMethodMap[M]["result"]> {
    if (this.closed) return Promise.reject(new FlareBridgeError("cancelled", { method }));
    const info = BRIDGE_METHODS[method];
    if (!info || info.since > this.hostBridge) return Promise.reject(new FlareBridgeError("method_not_found", { method }));
    if (options.signal?.aborted) return Promise.reject(new FlareBridgeError("cancelled", { method }));
    const id = `${this.prefix}-${++this.counter}`;
    const envelope: BridgeEnvelope = { bridge: hello ? BRIDGE_VERSION : this.hostBridge, id, type: "request", method, params };
    if (method === "plugin.http") {
      const http = params as BridgeMethodMap["plugin.http"]["params"];
      if (commandId !== undefined) envelope.commandId = commandId;
      if (byteLength(http.body) > 1024 * 1024 || byteLength(http.query) > MAX_BRIDGE_ENVELOPE_BYTES) {
        return Promise.reject(new FlareBridgeError("payload_too_large", { method }));
      }
    }
    const limit = method === "plugin.http" ? MAX_HTTP_ENVELOPE_BYTES : MAX_BRIDGE_ENVELOPE_BYTES;
    if (byteLength(envelope) > limit) {
      return Promise.reject(new FlareBridgeError("payload_too_large", { method }));
    }
    const timeout = options.timeoutMs ?? METHOD_TIMEOUTS[method] ?? this.defaultTimeout;
    return new Promise((resolve, reject) => {
      const entry: Pending = { method, resolve: resolve as (v: unknown) => void, reject, operation: info.operation };
      const start = () => {
        if (this.closed || options.signal?.aborted) {
          this.release(entry);
          reject(new FlareBridgeError("cancelled", { method }));
          return;
        }
        this.pending.set(id, entry);
        if (timeout > 0) {
          entry.timer = setTimeout(() => this.settle(id, new FlareBridgeError("timeout", { method })), timeout);
        }
        if (options.signal) {
          const onAbort = () => this.settle(id, new FlareBridgeError("cancelled", { method }));
          options.signal.addEventListener("abort", onAbort, { once: true });
          entry.abort = () => options.signal?.removeEventListener("abort", onAbort);
        }
        try {
          const reply = this.transport.send(envelope);
          if (reply && typeof (reply as Promise<unknown>).catch === "function") {
            (reply as Promise<unknown>).catch(() => this.settle(id, new FlareBridgeError("unavailable", { method })));
          }
        } catch {
          this.settle(id, new FlareBridgeError("unavailable", { method }));
        }
      };
      // Keep within the host's concurrent operations so a burst queues here instead of failing there.
      if (info.operation && this.running >= BRIDGE_CONCURRENT_OPERATIONS) {
        this.waiting.push(start);
      } else {
        if (info.operation) this.running++;
        start();
      }
    });
  }

  private release(entry: Pending) {
    if (!entry.operation) return;
    const next = this.waiting.shift();
    if (next) next();
    else this.running = Math.max(0, this.running - 1);
  }

  private settle(id: string, error: Error | undefined, result?: unknown) {
    const entry = this.pending.get(id);
    if (!entry) return; // late or unknown: dropped
    this.pending.delete(id);
    if (entry.timer) clearTimeout(entry.timer);
    entry.abort?.();
    this.release(entry);
    if (error) entry.reject(error);
    else entry.resolve(result ?? null);
  }

  private receive(raw: unknown) {
    if (!raw || typeof raw !== "object") return;
    const envelope = raw as Partial<BridgeEnvelope>;
    if (typeof envelope.bridge !== "number") return;
    if (envelope.type === "response" && typeof envelope.id === "string") {
      const method = this.pending.get(envelope.id)?.method;
      if (envelope.error && typeof envelope.error === "object") {
        const error = envelope.error;
        if ((method === "plugin.http" || method === "plugin.batch") && "status" in error && Number.isInteger(error.status)
            && error.status >= 400 && error.status <= 599 && typeof error.code === "string"
            && typeof error.message === "string" && typeof error.retryable === "boolean") {
          this.settle(envelope.id, new PluginHttpError(error.status, error.code, error.message, error.retryable));
        } else {
          this.settle(envelope.id, errorFromWire(error, method));
        }
      }
      else this.settle(envelope.id, undefined, envelope.result);
      return;
    }
    if (envelope.type === "event" && typeof envelope.event === "string") {
      this.dispatch(envelope.event as BridgeEvent, envelope.payload ?? {});
    }
  }

  private dispatch(event: BridgeEvent, payload: unknown) {
    if (event === "theme.changed") this.setTheme(payload as BridgeTheme);
    if (event === "locale.changed") this.setLocale((payload as { locale?: string }).locale);
    for (const handler of this.handlers.get(event) ?? []) {
      try {
        handler(payload);
      } catch (error) {
        // A failing handler must not stop the others.
        queueMicrotask(() => {
          throw error;
        });
      }
    }
  }

  private setTheme(theme: BridgeTheme | undefined) {
    if (!theme || (theme.mode !== "light" && theme.mode !== "dark")) return;
    this.currentTheme = theme;
    if (this.applyToDocument) applyTheme(theme);
  }

  private setLocale(locale: string | undefined) {
    if (typeof locale !== "string" || !locale) return;
    this.currentLocale = locale;
    if (this.applyToDocument) applyLocale(locale);
  }

  /**
   * Listens to an event topic; returns the function that stops listening. Subscribes with the host
   * the first time a topic is listened to. `lifecycle.revoked` is delivered without subscribing.
   */
  on<E extends BridgeEvent>(event: E, handler: Handler<E>): () => void {
    let set = this.handlers.get(event);
    if (!set) this.handlers.set(event, (set = new Set()));
    set.add(handler as (payload: unknown) => void);
    if (event !== "lifecycle.revoked" && !this.subscribed.has(event)) {
      this.subscribed.add(event);
      this.request("events.subscribe", { topics: [...this.subscribed] }).catch(() => this.subscribed.delete(event));
    }
    return () => set?.delete(handler as (payload: unknown) => void);
  }

  /** Stops listening and fails what is still waiting with `cancelled`. */
  close() {
    if (this.closed) return;
    this.closed = true;
    for (const id of [...this.pending.keys()]) this.settle(id, new FlareBridgeError("cancelled"));
    // Queued operations see `closed` when started and fail with `cancelled`.
    const queued = this.waiting.splice(0);
    this.running = 0;
    for (const start of queued) start();
    this.stop?.();
    this.stop = undefined;
  }

  readonly api = createPluginApi(
    (params, options) => this.request("plugin.http", params, options),
    (params, options) => this.request("plugin.batch", params, options),
  );

  readonly sealed = {
    /** The host collects the confidential field. Use commandId to check an unknown outcome. */
    run: async <T = unknown>(
      params: Omit<BridgeMethodMap["sealed.run"]["params"], "commandId"> & { commandId?: string },
      options?: RequestOptions,
    ): Promise<{ data: T; commandId?: string }> => {
      const commandId = params.commandId ?? nonceText();
      try {
        const result = await this.request("sealed.run", { ...params, commandId }, options);
        return { data: result.data as T, commandId: result.commandId ?? undefined };
      } catch (error) {
        if (isBridgeError(error, "outcome_unknown") || isBridgeError(error, "timeout")) {
          throw new FlareBridgeError(error.code, { method: error.method, commandId });
        }
        throw error;
      }
    },
  };

  readonly flow = {
    start: (params: BridgeMethodMap["flow.start"]["params"], options?: RequestOptions) =>
      this.request("flow.start", params, options),
    complete: (output?: unknown) =>
      this.request("flow.complete", output === undefined ? {} : { output }).then(() => undefined),
  };

  readonly ui = {
    navigate: (target: UiNavigateParams) => {
      if (!target.page === !target.bundleRoute || (target.bundleRoute && target.pluginId != null)) return Promise.reject(new FlareBridgeError("invalid_params", { method: "ui.navigate" }));
      return this.request("ui.navigate", target).then(() => undefined);
    },
    /** Shows protected material in the host viewer. */
    /** Open an owner-authorized image through its protected slot. PDFs cannot be previewed. */
    viewProtected: (params: UiViewProtectedParams) => this.request("ui.viewProtected", params).then(() => undefined),
    close: (result?: unknown) => this.request("ui.close", result === undefined ? {} : { result }).then(() => undefined),
    setTitle: (title: string) => this.request("ui.setTitle", { title }).then(() => undefined),
    toast: (message: string, kind: UiToastKind = "info") => {
      if (byteLength(message) > MAX_BRIDGE_MESSAGE_BYTES) return Promise.reject(new FlareBridgeError("payload_too_large", { method: "ui.toast" }));
      return this.request("ui.toast", { message, kind }).then(() => undefined);
    },
    /** Resolves true when the viewer confirmed. */
    confirm: async (params: UiConfirmParams): Promise<boolean> => {
      const result = await this.request("ui.confirm", { ...params, destructive: params.destructive ?? false });
      return Boolean(result?.confirmed);
    },
    resize: (height: number) => this.request("ui.resize", { height: Math.max(1, Math.round(height)) }).then(() => undefined),
    /** `https` only; the host asks the viewer and opens the system browser (D-13). */
    openExternal: (url: string) => {
      if (!isHttpsUrl(url)) return Promise.reject(new FlareBridgeError("invalid_params", { method: "ui.openExternal" }));
      return this.request("ui.openExternal", { url }).then(() => undefined);
    },
    /** Kept by the host and returned as `context.savedState` when it reloads this opening. */
    saveState: (state: unknown) => {
      if (byteLength(state) > MAX_BRIDGE_SAVED_STATE_BYTES) return Promise.reject(new FlareBridgeError("payload_too_large", { method: "ui.saveState" }));
      return this.request("ui.saveState", { state }).then(() => undefined);
    },
  };

  readonly host = {
    capability: <Args extends HostCapabilityArgs<HostCapabilityParams>>(...[name, params, options]: Args) => {
      const request = (params === undefined ? { name } : { name, params }) as HostCapabilityParams;
      return this.request("host.capability", request, options) as Promise<
        Args[0] extends UploadCapabilityName ? BridgeUploadResult : HostCapabilityResult
      >;
    },
  };

  readonly device = {
    supports: (name: "camera" | "documentCapture" | "scanCode" | "selectImage" | "selectFile" | "locationOnce"): boolean =>
      this.hello?.capabilities?.includes(name) ?? false,
    takePhoto: (upload: string, options?: RequestOptions) => this.pickDeviceFile("camera", upload, options),
    pickImage: (upload: string, options?: RequestOptions) => this.pickDeviceFile("selectImage", upload, options),
    pickFile: (upload: string, options?: RequestOptions) => this.pickDeviceFile("selectFile", upload, options),
    scanCode: async (options?: RequestOptions): Promise<BridgeScanResult> => {
      const result = await this.host.capability("scanCode", undefined, options);
      if (result && typeof result === "object" && "format" in result && result.format === "qr" && typeof result.text === "string") return result;
      throw new FlareBridgeError("invalid_envelope", { method: "host.capability" });
    },
    getLocation: async (precision: "coarse" | "fine" = "coarse", options?: RequestOptions): Promise<UiLocationValue> => {
      const result = await this.host.capability("locationOnce", { precision }, options);
      if (result && typeof result === "object" && "location" in result &&
          Number.isFinite(result.location?.latitude) && Number.isFinite(result.location?.longitude)) {
        return result.location;
      }
      throw new FlareBridgeError("invalid_envelope", { method: "host.capability" });
    },
  };

  private async pickDeviceFile(
    name: "camera" | "selectImage" | "selectFile",
    upload: string,
    options?: RequestOptions,
  ): Promise<BridgeUploadResult> {
    const result = await this.host.capability(name, { upload }, options);
    if (result && "fileId" in result && typeof result.fileId === "string" && result.fileId &&
        typeof result.contentType === "string" && Number.isSafeInteger(result.size) && result.size > 0) return result;
    throw new FlareBridgeError("invalid_envelope", { method: "host.capability" });
  }

  readonly people = {
    resolve: async (userIds: string[]): Promise<BridgePerson[]> => {
      const unique = [...new Set(userIds)];
      if (unique.length > MAX_BRIDGE_PEOPLE) return Promise.reject(new FlareBridgeError("invalid_params", { method: "people.resolve" }));
      if (unique.length === 0) return [];
      const result = await this.request("people.resolve", { userIds: unique });
      return result?.people ?? [];
    },
  };

  readonly media = {
    /**
     * A private file of this plugin as a `blob:` address (with its type and size). The host answers a `data:`
     * address; it becomes a Blob here, bounded by {@link MAX_BRIDGE_MEDIA_BYTES}. Revoke the address with
     * `URL.revokeObjectURL` once it is no longer shown.
     */
    read: async (fileId: string): Promise<MediaReadResult> => mediaBlob(await this.request("media.read", { fileId })),
  };

  readonly storage = {
    get: async <T = unknown>(key: string): Promise<T | null> => ((await this.request("storage.get", { key }))?.value ?? null) as T | null,
    set: (key: string, value: unknown) => {
      if (value === null || value === undefined) return Promise.reject(new FlareBridgeError("invalid_params", { method: "storage.set" }));
      if (byteLength(value) > MAX_BRIDGE_STORAGE_VALUE_BYTES) return Promise.reject(new FlareBridgeError("payload_too_large", { method: "storage.set" }));
      return this.request("storage.set", { key, value }).then(() => undefined);
    },
    remove: (key: string) => this.request("storage.remove", { key }).then(() => undefined),
    keys: async (prefix?: string): Promise<string[]> => (await this.request("storage.keys", prefix ? { prefix } : {}))?.keys ?? [],
  };

  readonly clipboard = {
    /** Needs a recent user gesture, which the host records itself. */
    write: (text: string) => {
      if (byteLength(text) > MAX_BRIDGE_CLIPBOARD_BYTES) return Promise.reject(new FlareBridgeError("payload_too_large", { method: "clipboard.write" }));
      return this.request("clipboard.write", { text }).then(() => undefined);
    },
  };

  readonly diag = {
    /** Logged only in development builds or when the application turned diagnostics on; never fails the caller. */
    log: (level: DiagLevel, message: string) => {
      const text = message.length > MAX_BRIDGE_DIAG_BYTES ? message.slice(0, MAX_BRIDGE_DIAG_BYTES / 4) : message;
      return this.request("diag.log", { level, message: text }).then(
        () => undefined,
        () => undefined,
      );
    },
  };
}

/** `https://host…`, no credentials, no whitespace or backslash: the protocol's `is_https_url`. */
export function isHttpsUrl(url: string): boolean {
  if (url.length > 2048 || /[\s\\\u0000-\u001f\u007f]/.test(url) || !url.startsWith("https://")) return false;
  try {
    const parsed = new URL(url);
    return parsed.protocol === "https:" && parsed.hostname.length > 0 && !parsed.username && !parsed.password;
  } catch {
    return false;
  }
}

const DATA_URL = /^data:([a-z0-9!#$&^_.+-]+\/[a-z0-9!#$&^_.+-]+)?((?:;[a-z0-9-]+=[^;,]*)*);base64,([A-Za-z0-9+/]*={0,2})$/i;

/**
 * `media.read`'s answer as the bundle gets it: a host's `data:` address decoded into a Blob (at most
 * {@link MAX_BRIDGE_MEDIA_BYTES}) and handed out as a `blob:` address; a `blob:` address passes as it is. Anything
 * else, or a malformed or oversized `data:` address, is refused without reading further.
 */
export function mediaBlob(result: MediaReadResult | null | undefined): MediaReadResult {
  const url = typeof result?.url === "string" ? result.url : "";
  if (url.startsWith("blob:")) return result as MediaReadResult;
  if (!url.startsWith("data:")) throw new FlareBridgeError("internal", { method: "media.read" });
  // Base64 is 4 characters for 3 bytes; the header is short. Check the length before decoding anything.
  if (url.length > Math.ceil(MAX_BRIDGE_MEDIA_BYTES / 3) * 4 + 256) {
    throw new FlareBridgeError("payload_too_large", { method: "media.read" });
  }
  const match = DATA_URL.exec(url);
  if (!match) throw new FlareBridgeError("internal", { method: "media.read" });
  let binary: string;
  try {
    binary = atob(match[3] ?? "");
  } catch {
    throw new FlareBridgeError("internal", { method: "media.read" });
  }
  if (binary.length > MAX_BRIDGE_MEDIA_BYTES) throw new FlareBridgeError("payload_too_large", { method: "media.read" });
  const bytes = new Uint8Array(binary.length);
  for (let i = 0; i < binary.length; i++) bytes[i] = binary.charCodeAt(i);
  const contentType = (match[1] ?? result?.contentType ?? "application/octet-stream").toLowerCase();
  const blob = new Blob([bytes], { type: contentType });
  return { url: URL.createObjectURL(blob), contentType, size: bytes.length };
}

/** Connects to the host this page runs in and performs the handshake. */
export async function connect(options: ConnectOptions = {}): Promise<FlareBridgeClient> {
  const transport = options.transport ?? detectTransport();
  if (!transport) throw new FlareBridgeError("unavailable", { method: "host.hello" });
  const client = new FlareBridgeClient(transport, options);
  try {
    await client.handshake(options.helloTimeoutMs);
  } catch (error) {
    client.close();
    throw error;
  }
  return client;
}

let defaultClient: Promise<FlareBridgeClient> | undefined;

/** The default plugin API; connects to the current host on the first request. */
async function getDefaultClient() {
  defaultClient ??= connect().catch((error: unknown) => {
    defaultClient = undefined;
    if (error instanceof FlareBridgeError) {
      throw new PluginHttpError(HTTP_BRIDGE_STATUS[error.code] ?? 500, error.code, error.message, error.retryable);
    }
    throw error;
  });
  return defaultClient;
}
export const api = createPluginApi(
  async (params, options) => (await getDefaultClient()).request("plugin.http", params, options),
  async (params, options) => (await getDefaultClient()).request("plugin.batch", params, options),
);
