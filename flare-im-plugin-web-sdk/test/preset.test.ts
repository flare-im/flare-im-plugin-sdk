import { spawnSync } from "node:child_process";
import { existsSync, readFileSync, readdirSync, rmSync } from "node:fs";
import { dirname, join, relative } from "node:path";
import { fileURLToPath } from "node:url";

import vue from "@vitejs/plugin-vue";
import { build } from "vite";
import { describe, expect, it } from "vitest";

import { checkBundleManifest, checkEntryHtml, checkFiles, flareBundle, flareVueOptions, isBundlePath, scanScript } from "../vite-preset/index.mjs";

const here = dirname(fileURLToPath(import.meta.url));
const app = join(here, "fixtures", "app");
const dist = join(app, "dist");
const cliManifest = join(here, "..", "..", "flare-im-plugin-cli", "Cargo.toml");

function files(dir: string, root = dir, out: Record<string, Buffer> = {}) {
  for (const entry of readdirSync(dir, { withFileTypes: true })) {
    const path = join(dir, entry.name);
    if (entry.isDirectory()) files(path, root, out);
    else out[relative(root, path).split("\\").join("/")] = readFileSync(path);
  }
  return out;
}

/** `flare-plugin bundle verify`: `$FLARE_PLUGIN_CLI`, else `cargo run` of the CLI in this repository. */
function verifyWithCli(path: string) {
  const cli = process.env.FLARE_PLUGIN_CLI;
  const run = cli
    ? spawnSync(cli, ["bundle", "verify", path], { encoding: "utf8" })
    : spawnSync("cargo", ["run", "--quiet", "--manifest-path", cliManifest, "--", "bundle", "verify", path], {
        encoding: "utf8",
        env: { ...process.env, RUSTC_WRAPPER: "" },
      });
  return run;
}

it("validates slot ids, MIME lists and byte bounds while building", () => {
  const route = {
    prepareOperation: "example.notice.prepare", completeOperation: "example.notice.complete", purpose: "proof",
  };
  const slot = {
    id: "proof", accept: ["image/jpeg", "application/pdf"], maxBytes: 5242880,
    protected: true, upload: route, readOperation: "example.notice.read_own",
  };
  const manifest = { id: "board", bridge: 1, uploads: [slot] };
  expect(checkBundleManifest(manifest)).toEqual([]);
  for (const uploads of [[slot, slot], [{ ...slot, maxBytes: 10485760 }], [{ ...slot, accept: ["image/*"] }]]) {
    expect(checkBundleManifest({ ...manifest, uploads })).toContain("bundle.json: invalid or duplicate upload slot");
  }
});

describe("vite preset", () => {
  it("builds a Vue bundle that passes the bundle rules and the protocol's check", async () => {
    rmSync(dist, { recursive: true, force: true });
    await build({
      root: app,
      configFile: false,
      logLevel: "silent",
      plugins: [vue(flareVueOptions), ...flareBundle()],
    });
    const output = files(dist);
    const paths = Object.keys(output);
    expect(paths).toContain("index.html");
    expect(paths).toContain("bundle.json");
    for (const path of paths) expect(isBundlePath(path), path).toBe(true);
    expect(paths.some((p) => p.endsWith(".map"))).toBe(false);
    expect(paths.some((p) => p.endsWith(".js"))).toBe(true);
    expect(paths.some((p) => p.endsWith(".css"))).toBe(true);

    const html = output["index.html"].toString("utf8");
    expect(checkEntryHtml(html)).toEqual([]);
    expect(html).toMatch(/src="\.\/assets\//);

    const rest: Record<string, Buffer> = { ...output };
    delete rest["bundle.json"];
    const { errors, findings } = checkFiles(rest);
    expect(errors).toEqual([]);
    expect(findings).toEqual([]);

    // Templates were compiled at build time: no runtime compiler in the output.
    const scripts = paths.filter((p) => p.endsWith(".js")).map((p) => output[p].toString("utf8")).join("\n");
    expect(scripts).not.toContain("new Function(");
    expect(JSON.parse(output["bundle.json"].toString("utf8"))).toMatchObject({ id: "dashboard", bridge: 1, entry: "index.html" });

    const run = verifyWithCli(dist);
    expect(run.status, `${run.stdout}\n${run.stderr}`).toBe(0);
    expect(run.stdout).toContain("bundle dashboard");
  });

  it("accepts named flow references and refuses malformed and duplicate ones", () => {
    const manifest = { id: "dashboard", bridge: 1, permissions: ["flow"],
      flows: [{ flow: "flow.review" }, { pluginId: "@funds", flow: "flow.pay" }],
      capabilities: ["documentCapture", "reauthenticate"] };
    expect(checkBundleManifest(manifest)).toEqual([]);
    expect(checkBundleManifest({ ...manifest, flows: [{ flow: "plugin.example.flow.review" }] }))
      .toContain("bundle.json: expected a relative flow.<name> and optional pluginId or @alias");
    expect(checkBundleManifest({ ...manifest, flows: [{ flow: "flow.review" }, { flow: "flow.review" }] }))
      .toContain("bundle.json: duplicate flow");
  });

  it("refuses what a bundle may not hold", () => {
    const entry = '<!doctype html><script type="module" src="./assets/a.js"></script>';
    const ok = { "index.html": entry, "assets/a.js": "1" };
    expect(checkFiles(ok).errors).toEqual([]);
    expect(checkFiles({ ...ok, "assets/A-1.js": "1" }).errors).toHaveLength(1);
    expect(checkFiles({ ...ok, "assets/a.js.map": "{}" }).errors).toHaveLength(1);
    expect(checkFiles({ ...ok, "assets/a.mjs": "1" }).errors).toHaveLength(1);
    expect(checkFiles({ ...ok, "assets/a.wasm": "1" }).errors).toHaveLength(1);
    expect(checkFiles({ ...ok, "assets/photo.jpg": "1" }).errors).toHaveLength(1);
    expect(checkFiles({ ...ok, "other.html": "<p>" }).errors).toHaveLength(1);
    expect(checkFiles({ ...ok, ".hidden/a.js": "1" }).errors).toHaveLength(1);
    expect(checkFiles({ ...ok, "assets/a.css": "a{background:url(https://x/y.png)}" }).errors).toHaveLength(1);
    expect(checkFiles({ "assets/a.js": "1" }).errors).toContain("missing entry index.html");
  });

  it("refuses unsafe entry documents", () => {
    expect(checkEntryHtml("<script>alert(1)</script>")).not.toEqual([]);
    expect(checkEntryHtml('<script src="https://cdn.example.com/x.js"></script>')).not.toEqual([]);
    expect(checkEntryHtml('<script src="//cdn.example.com/x.js"></script>')).not.toEqual([]);
    expect(checkEntryHtml('<link rel="stylesheet" href="/x.css">')).not.toEqual([]);
    expect(checkEntryHtml('<img src="a.png" onerror="x()">')).not.toEqual([]);
    expect(checkEntryHtml('<a href="javascript:x()">x</a>')).not.toEqual([]);
    expect(checkEntryHtml('<base href="./">')).not.toEqual([]);
    expect(checkEntryHtml('<meta http-equiv="refresh" content="0">')).not.toEqual([]);
    expect(checkEntryHtml("<iframe></iframe>")).not.toEqual([]);
    expect(checkEntryHtml('<!-- <script>x</script> --><script type="module" src="./a.js"></script>')).toEqual([]);
  });

  it("finds eval-style code", () => {
    expect(scanScript("eval('1')")).toEqual(["eval"]);
    expect(scanScript("x.eval('1'); retrieval(1)")).toEqual([]);
    expect(scanScript("new Function('a', 'return a')")).toEqual(["new_function"]);
    expect(scanScript('import("https://evil.example/x.js")')).toEqual(["external_import"]);
    expect(scanScript('import("./chunk.js")')).toEqual([]);
  });
});

if (!existsSync(cliManifest)) throw new Error(`expected the CLI at ${cliManifest}`);
