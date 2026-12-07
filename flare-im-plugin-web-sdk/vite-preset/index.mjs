// Vite preset for Flare plugin web bundles.
//
//   // vite.config.ts
//   import vue from "@vitejs/plugin-vue";
//   import { defineFlareBundleConfig, flareVueOptions } from "@flare-im/plugin-sdk-web/vite";
//   export default defineFlareBundleConfig({ plugins: [vue(flareVueOptions)] });
//
// What it fixes, whatever the project config says:
// - relative paths (`base: "./"`): the bundle is served under a content-addressed prefix;
// - lowercase `[a-z0-9._/-]` output names with base36 hashes, the only paths a bundle may hold;
// - no source maps, no inlined assets, no module preload polyfill, no eval-style output;
// - Vue's runtime build (templates compiled at build time; the CSP has no 'unsafe-eval');
// - `bundle.json` written from the project's `bundle.json`;
// - the output checked against the bundle rules (./check.mjs), and optionally with
//   `flare-plugin bundle verify`, which runs the protocol's `check_archive`.
import { spawnSync } from "node:child_process";
import { existsSync, readFileSync, readdirSync } from "node:fs";
import { createRequire } from "node:module";
import { basename, extname, isAbsolute, join, resolve } from "node:path";

import { flareDevHost } from "../dev-host/index.mjs";
import { BUNDLE_MANIFEST_ENTRY, bundleName, checkBundleManifest, checkFiles } from "./check.mjs";

export { checkFiles, checkBundleManifest, checkEntryHtml, isBundlePath, scanScript, bundleName } from "./check.mjs";

/** Options for `@vitejs/plugin-vue`: `flare-*` tags are the SDK's custom elements. */
export const flareVueOptions = {
  template: { compilerOptions: { isCustomElement: (tag) => tag.startsWith("flare-") } },
};

function readManifest(root, option) {
  if (option && typeof option === "object") return { ...option };
  const path = isAbsolute(option ?? "") ? option : join(root, option ?? BUNDLE_MANIFEST_ENTRY);
  if (!existsSync(path)) throw new Error(`flare bundle: ${path} not found; every bundle has a bundle.json`);
  return JSON.parse(readFileSync(path, "utf8"));
}

function vueRuntime(root) {
  try {
    const require = createRequire(join(root, "package.json"));
    return require.resolve("vue/dist/vue.runtime.esm-bundler.js");
  } catch {
    return undefined; // not a Vue project
  }
}

/** Every file under `dir` by bundle path, hidden ones included so the check can refuse them. */
function walk(dir, prefix, files) {
  for (const entry of readdirSync(dir, { withFileTypes: true })) {
    const path = prefix ? `${prefix}/${entry.name}` : entry.name;
    if (entry.isDirectory()) walk(join(dir, entry.name), path, files);
    else files[path] = readFileSync(join(dir, entry.name));
  }
}

const chunkName = (chunk) => `assets/${bundleName(chunk.name)}-[hash].js`;
function assetName(info) {
  const original = info.names?.[0] ?? info.name ?? "asset";
  const ext = extname(original).toLowerCase();
  return `assets/${bundleName(basename(original, extname(original)))}-[hash]${ext}`;
}

/**
 * The preset's plugins.
 * @param {import("./index").FlareBundleOptions} [options]
 */
export function flareBundle(options = {}) {
  let root = process.cwd();
  let outDir = "dist";
  let manifest;
  const allowScriptFindings = options.allowScriptFindings ?? false;

  const build = {
    name: "flare-plugin-bundle",
    enforce: "post",
    config(config) {
      root = resolve(config.root ?? process.cwd());
      const runtime = vueRuntime(root);
      return {
        base: "./",
        resolve: runtime ? { alias: [{ find: /^vue$/, replacement: runtime }] } : undefined,
        define: {
          __VUE_OPTIONS_API__: "true",
          __VUE_PROD_DEVTOOLS__: "false",
          __VUE_PROD_HYDRATION_MISMATCH_DETAILS__: "false",
        },
        esbuild: { legalComments: "none" },
        build: {
          target: "es2020",
          assetsDir: "assets",
          assetsInlineLimit: 0,
          sourcemap: false,
          cssCodeSplit: true,
          modulePreload: { polyfill: false },
          manifest: false,
          ssrManifest: false,
          copyPublicDir: true,
          rollupOptions: {
            output: {
              format: "es",
              hashCharacters: "base36",
              entryFileNames: chunkName,
              chunkFileNames: chunkName,
              assetFileNames: assetName,
            },
          },
        },
      };
    },
    configResolved(config) {
      root = config.root;
      outDir = config.build.outDir;
      if (config.command !== "build") return;
      if (config.base !== "./") throw new Error("flare bundle: base must be './'");
      if (config.build.sourcemap) throw new Error("flare bundle: source maps are not bundle files");
      manifest = readManifest(root, options.manifest);
      manifest.entry ??= "index.html";
      const problems = checkBundleManifest(manifest);
      if (problems.length) throw new Error(`flare bundle:\n  ${problems.join("\n  ")}`);
    },
    generateBundle() {
      if (!manifest) return;
      this.emitFile({ type: "asset", fileName: BUNDLE_MANIFEST_ENTRY, source: `${JSON.stringify(manifest, null, 2)}\n` });
    },
    closeBundle() {
      if (!manifest) return;
      // Read back what was written, public/ copies included: that is what gets packed.
      const dir = resolve(root, outDir);
      const files = {};
      walk(dir, "", files);
      delete files[BUNDLE_MANIFEST_ENTRY];
      const { errors, findings } = checkFiles(files, manifest.entry);
      const refused = allowScriptFindings ? [] : findings.map((f) => `${f.path}: ${f.code} (the CSP refuses it at run time)`);
      if (allowScriptFindings) for (const f of findings) this.warn(`${f.path}: ${f.code}`);
      if (errors.length || refused.length) throw new Error(`flare bundle refused:\n  ${[...errors, ...refused].join("\n  ")}`);
      if (!options.verify) return;
      const cli = options.verify.cli ?? process.env.FLARE_PLUGIN_CLI ?? "flare-plugin";
      const args = ["bundle", "verify", dir];
      if (options.verify.plugin) args.push("--plugin", resolve(root, options.verify.plugin));
      const run = spawnSync(cli, args, { stdio: "inherit" });
      if (run.status !== 0) throw new Error(`flare bundle: ${cli} ${args.join(" ")} failed`);
    },
  };

  return [build, flareDevHost(options.devHost ?? {})];
}

/** A Vite config with the preset applied; `config` is merged under it. */
export function defineFlareBundleConfig(config = {}, options = {}) {
  return { ...config, plugins: [...(config.plugins ?? []), ...flareBundle(options)] };
}
