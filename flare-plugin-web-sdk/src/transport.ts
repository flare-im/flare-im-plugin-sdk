// How envelopes reach the host. The bundle never talks to the network (CSP `connect-src 'none'`);
// every host gives it one message channel, found here in this order:
//
// - iOS (`WKScriptMessageHandlerWithReply`): `window.webkit.messageHandlers.flareBridge`.
//   `postMessage(envelope)` resolves with the response envelope. Events arrive through
//   `window.__flareBridgeDeliver(envelope)`, which the host calls with `evaluateJavaScript`.
// - Android (`WebViewCompat.addWebMessageListener`, object name `flareBridge`):
//   `flareBridge.postMessage(json)` sends; responses and events come back as `message` events
//   on the same object, `data` a JSON string.
// - Web and Tauri (sandboxed iframe): `parent.postMessage(envelope, "*")` sends (the document
//   has an opaque origin, so no target origin can be named); only `message` events whose
//   `source` is `window.parent` are read.
import type { BridgeEnvelope } from "./types.gen";

export type Receive = (envelope: unknown) => void;

export interface BridgeTransport {
  /** `ios`, `android`, `frame`, or a test name. */
  readonly kind: string;
  /** Sends one envelope; a transport whose channel replies inline resolves with the reply. */
  send(envelope: BridgeEnvelope): void | Promise<unknown>;
  /** Starts delivering incoming envelopes; returns the function that stops it. */
  listen(receive: Receive): () => void;
}

interface ReplyHandler {
  postMessage(message: unknown): Promise<unknown> | unknown;
}

interface WebMessagePort {
  postMessage(message: string): void;
  addEventListener?(type: "message", listener: (event: { data: unknown }) => void): void;
  removeEventListener?(type: "message", listener: (event: { data: unknown }) => void): void;
  onmessage?: ((event: { data: unknown }) => void) | null;
}

interface BridgeWindow {
  parent: unknown;
  webkit?: { messageHandlers?: { flareBridge?: ReplyHandler } };
  flareBridge?: WebMessagePort;
  __flareBridgeDeliver?: Receive;
  addEventListener(type: "message", listener: (event: MessageEvent) => void): void;
  removeEventListener(type: "message", listener: (event: MessageEvent) => void): void;
}

/** Parses what a channel delivered: an envelope object or its JSON text. */
export function decodeIncoming(data: unknown): unknown {
  if (typeof data !== "string") return data;
  try {
    return JSON.parse(data);
  } catch {
    return undefined;
  }
}

function iosTransport(win: BridgeWindow, handler: ReplyHandler): BridgeTransport {
  let receiver: Receive | undefined;
  return {
    kind: "ios",
    send(envelope) {
      return Promise.resolve(handler.postMessage(envelope)).then((reply) => {
        if (reply !== undefined && reply !== null) receiver?.(decodeIncoming(reply));
        return reply;
      });
    },
    listen(receive) {
      receiver = receive;
      win.__flareBridgeDeliver = (envelope) => receive(decodeIncoming(envelope));
      return () => {
        receiver = undefined;
        delete win.__flareBridgeDeliver;
      };
    },
  };
}

function androidTransport(port: WebMessagePort): BridgeTransport {
  return {
    kind: "android",
    send(envelope) {
      port.postMessage(JSON.stringify(envelope));
    },
    listen(receive) {
      const listener = (event: { data: unknown }) => receive(decodeIncoming(event.data));
      if (port.addEventListener) {
        port.addEventListener("message", listener);
        return () => port.removeEventListener?.("message", listener);
      }
      port.onmessage = listener;
      return () => {
        port.onmessage = null;
      };
    },
  };
}

function frameTransport(win: BridgeWindow): BridgeTransport {
  const parent = win.parent as { postMessage(message: unknown, targetOrigin: string): void };
  return {
    kind: "frame",
    send(envelope) {
      parent.postMessage(envelope, "*");
    },
    listen(receive) {
      const listener = (event: MessageEvent) => {
        if (event.source !== win.parent) return;
        receive(decodeIncoming(event.data));
      };
      win.addEventListener("message", listener);
      return () => win.removeEventListener("message", listener);
    },
  };
}

/** The channel of the host this page runs in, or `undefined` outside any host. */
export function detectTransport(win: unknown = globalThis): BridgeTransport | undefined {
  const w = win as BridgeWindow;
  const ios = w.webkit?.messageHandlers?.flareBridge;
  if (ios && typeof ios.postMessage === "function") return iosTransport(w, ios);
  if (w.flareBridge && typeof w.flareBridge.postMessage === "function") return androidTransport(w.flareBridge);
  if (w.parent && w.parent !== win) return frameTransport(w);
  return undefined;
}
