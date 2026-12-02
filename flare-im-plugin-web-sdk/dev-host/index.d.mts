import type { Plugin } from "vite";

export interface FlareDevHostOptions {
  /** The mocks module, relative to the project root (default `dev-mocks.mjs`, `.js` or `.ts`). */
  mocks?: string;
  /** `bundle.json` path relative to the root (default `bundle.json`). */
  manifest?: string;
  /** Bridge permissions the "application" approved; default: all `bundle.json` asks for. */
  approvedPermissions?: string[];
  /** Operations `plugin.query` may call; default: all `bundle.json` operations. */
  queryOperations?: string[];
  /** Operations `plugin.command` must refuse, as the catalog's `transientOperations`. */
  transientOperations?: string[];
  /** Capabilities the mock host offers; default: all `bundle.json` capabilities. */
  hostCapabilities?: string[];
  /** Fields of the `host.hello` result (pluginId, version, contributionId, route, arguments, presentation, conversation). */
  hello?: Record<string, unknown>;
  /** Send a CSP close to the production one with the framed document (default true). */
  csp?: boolean;
}

export declare function flareDevHost(options?: FlareDevHostOptions): Plugin;
