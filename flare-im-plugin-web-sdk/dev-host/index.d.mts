import type { Plugin } from "vite";
import type { BridgeMethod, FlowRef, FlowResult, SealedField, SealedKind } from "../src/types.gen";

export interface FlareDevHostOptions {
  /** The mocks module, relative to the project root (default `dev-mocks.mjs`, `.js` or `.ts`). */
  mocks?: string;
  /** `bundle.json` path relative to the root (default `bundle.json`). */
  manifest?: string;
  /** Bridge permissions the "application" approved; default: all `bundle.json` asks for. */
  approvedPermissions?: string[];
  /** Platform manifest containing HTTP routes, relative to the root. Defaults to ../manifest.json. */
  pluginManifest?: string;
  audience?: "user" | "staff";
  httpFault?: "none" | "offline" | "timeout" | "unauthenticated" | "revoked";
  /** The mocked plugin catalog’s transient commands, used for reauthentication and refused by direct calls. */
  transientOperations?: string[];
  /** Operations that require the mock host's sealed prompt. */
  sealedOperations?: Record<string, SealedField>;
  /** Journey references available in the mock catalog. Defaults to the bundle's flows. */
  flowTargets?: FlowRef[];
  /** Open the mocked bundle as a journey entry, enabling flow.complete. */
  flowEntry?: boolean;
  /** A simulated recovered result, replayed once when the bundle subscribes. */
  recoveredFlowResult?: FlowResult;
  /** Dependency ids and aliases available for cross-plugin navigation. */
  navigationTargets?: string[];
  /** Historical files the simulated owner-scoped queries authorize, keyed by fileId. */
  protectedFiles?: Record<string, { upload: string; contentType: string }>;
  /** Capabilities the mock host offers; default: all `bundle.json` capabilities. */
  hostCapabilities?: string[];
  /** Methods implemented by the mock host. Defaults to all methods in this bridge version. */
  hostMethods?: BridgeMethod[];
  /** Kinds collected by the simulated sealed panel. Defaults to pin and password. */
  sealedKinds?: SealedKind[];
  /** Fields of the `host.hello` result (pluginId, version, contributionId, route, arguments, presentation, conversation). */
  hello?: Record<string, unknown>;
  /** Send a CSP close to the production one with the framed document (default true). */
  csp?: boolean;
}

export declare function flareDevHost(options?: FlareDevHostOptions): Plugin;
