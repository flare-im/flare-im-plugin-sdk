import type { Plugin, UserConfig } from "vite";

import type { FlareDevHostOptions } from "../dev-host/index.mjs";

export interface FlareBundleOptions {
  /** `bundle.json` as an object, or its path relative to the project root (default `bundle.json`). */
  manifest?: string | Record<string, unknown>;
  /** Warn instead of failing on `eval(`, `new Function(` and external `import(` in scripts. Default false. */
  allowScriptFindings?: boolean;
  /**
   * Also run `flare-plugin bundle verify <outDir> [--plugin <dir>]` after the build: the protocol's
   * own check. `cli` defaults to `$FLARE_PLUGIN_CLI`, then `flare-plugin` on the PATH.
   */
  verify?: false | { cli?: string; plugin?: string };
  /** The local mock host served by `vite` (dev only). */
  devHost?: FlareDevHostOptions;
}

export declare const flareVueOptions: {
  template: { compilerOptions: { isCustomElement: (tag: string) => boolean } };
};

export declare function flareBundle(options?: FlareBundleOptions): Plugin[];
export declare function defineFlareBundleConfig(config?: UserConfig, options?: FlareBundleOptions): UserConfig;

export declare function checkFiles(
  files: Record<string, string | Uint8Array>,
  entry?: string,
): { errors: string[]; findings: Array<{ path: string; code: "eval" | "new_function" | "external_import" }> };
export declare function checkBundleManifest(manifest: unknown): string[];
export declare function checkEntryHtml(html: string): string[];
export declare function isBundlePath(path: string): boolean;
export declare function scanScript(text: string): Array<"eval" | "new_function" | "external_import">;
export declare function bundleName(name: string): string;
