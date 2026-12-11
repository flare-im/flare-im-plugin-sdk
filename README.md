# Flare Plugin DevKit

English · [Simplified Chinese](README.zh-CN.md)

The developer SDK for Flare IM plugins, gRPC or WebAssembly: the `flare-plugin` command, the shared plugin kit, the plugin protocol, the Web SDK, and a manifest schema and example template. The Apache-2.0 host integration library that plugins and Core link, and the bounded server WASM runtime, live in [flare-im-plugin-runtime](https://github.com/flare-im/flare-im-plugin-runtime).

Start with [Build your own plugin](https://github.com/flare-im/flare-im-plugin-runtime/blob/main/flare-im-plugin-host/docs/build-your-own-plugin.md). The [echo plugin](https://github.com/flare-im/flare-im-plugin-runtime/blob/main/flare-im-plugin-host/examples/echo_plugin.rs) demonstrates the host contract.

## The flare-plugin command

Install it from this repository:

```sh
cargo install --path flare-im-plugin-cli
```

| Command | What it does |
|---|---|
| `flare-plugin new plugin acme.poll` | Creates `acme.poll/` with a manifest, README and changelog |
| `flare-plugin new plugin acme.bulletin --pages both` | Creates a runnable service with independently optional Vue App and staff pages |
| `flare-plugin new plugin acme.bulletin --pages both --read-from acme.directory` | Includes a delegated gRPC query to `acme.directory.facts`. Enable it per app with `useServiceMessage` |
| `flare-plugin new metaservice acme.directory --pages none` | Creates a service with a delegated operation. Both starters accept `none`, `app`, `admin` or `both` |
| `flare-plugin new hook spam-filter` | Creates a `pre_send` hook service in `spam-filter/` |
| `flare-plugin check <dir>` | Validates `manifest.json`, prints warnings and the derived plugin kind |
| `flare-plugin pack <dir> [--server <program>] --key <file> --key-id <id>` | Puts the server program (a linux x86-64 build, or a wasm module) at `server/plugin`, writes its digest into the manifest's `artifact`, signs the manifest and writes a reproducible `.fpkg` |
| `flare-plugin publish <file> --url <console> --token <token>` | Uploads a package to the platform |
| `flare-plugin dev <dir> --app <id> --url <core admin> --token <token>` | Registers a separately started local process in a development application and re-registers it when `manifest.json` changes. The default `--process` uses loopback HTTP. Set `product.allow_insecure_local = true` on the process and bind it to a loopback IP. `--vocabulary 1` previews older clients. |
| `flare-plugin bundle build <web-dir> [--plugin <dir>]` | Runs the web project's build, then checks its output with the platform's web bundle rules |
| `flare-plugin bundle verify <dist or file.fwb> [--plugin <dir>]` | Checks a build or a packed bundle; with a plugin directory, also its operations, capabilities and the digest the manifest declares |
| `flare-plugin bundle pack <dist> --plugin <dir>` | Writes a reproducible `.fwb` and records its digest and size in the manifest's `webBundles`; sign the plugin with `flare-plugin pack` afterwards |

`--key` takes a PKCS#8 PEM Ed25519 private key. `--token` also reads `FLARE_PLUGIN_TOKEN`, which keeps it out of your shell history.

Clone [flare-im-plugin-runtime](https://github.com/flare-im/flare-im-plugin-runtime), [flare-im-core-protocol-grpc](https://github.com/flare-im/flare-im-core-protocol-grpc) and [flare-im-server-runtime](https://github.com/flare-im/flare-im-server-runtime) alongside this repository; `flare-im-plugin-sdk` builds on the host library in flare-im-plugin-runtime. Run `cargo test --workspace` from the repository root. The protobuf compiler must be on PATH.

The template contains placeholder artifact metadata. Replace it with the digest and signature reference from your release pipeline. `flare-plugin check` warns until you do.

Use the public sibling source checkouts for development and CI.

See the [manifest schema](schema/) and [template](template/) when validating or generating a plugin manifest.

## Web bundles

Most plugin UI is declarative: blocks, inputs and actions in the manifest that the design kit draws on every platform. A page, a card's "view all" detail or a "+" form that blocks cannot express can ship as a web bundle: a reviewed set of static files that runs sandboxed on its own origin, with no cookies, no network and no host objects, and reaches the host only through the bridge. The message card itself stays declarative.

- Start from [template/web-bundle](template/web-bundle/). The main entry of `@flareim/plugin-sdk-web` exports the framework-independent typed bridge client. Plain JavaScript or TypeScript, React, Vue, and Svelte can call `connect()` and use the same `client.device`, `client.plugin`, `client.ui`, `client.storage`, and event APIs. Vue projects can use `useFlare()` from `@flareim/plugin-sdk-web/vue`. The SDK also includes CSS theme variables, Web Components, and the `defineFlareBundleConfig` Vite preset.
- `vite` serves a mock host at `/__flare/` that checks envelopes, permissions and rates in the same order as the engine. Handlers in `dev-mocks.mjs` answer queries and commands, and may forward them to a lab stack.
- The bundle's `bundle.json` names its entry, bridge version, bridge permissions (`plugin.http`, `ui.navigate`, `ui.openExternal`, `people.resolve`, `media.read`, `storage`, `clipboard`), the manifest operations it calls (never a transient one) and the host capabilities it uses. The granted set is `bundle.json` intersected with what the application approved.
- Limits: 10 MiB packed, 20 MiB unpacked, 512 files, 4 MiB per file; lowercase paths; html (the entry only), js, css, json, woff2, png, svg and webp. The entry has no inline or external scripts, no event attributes and no `javascript:` addresses. The preset fails the build on `eval`, `new Function` or an external `import()`.
- Declare the bundle in the manifest (`clientExtensions.webBundles`) and open it from a contribution variant that lists a declarative fallback after it. `flare-plugin bundle pack` fills in the digest and size.
- Platform staff upload the `.fwb`, and a second reviewer approves it before any application can apply the version. Withdrawing a bundle closes pages already open and is final for that version.
- Hosts offer bundles from Chromium 111, Firefox 115 and Safari 16 on the web, Android System WebView 111 and iOS 16. Older hosts, and deployments with web bundles turned off, get the declarative variant. A page reads its declarative form first and switches to the bundle only when the answer is marked `bundle: true`; a failed open stays on the declarative page.
- `client.media.read(fileId)` resolves to `{url: "blob:…", contentType, size}`: the host answers with a `data:` address of at most 4 MiB (`MAX_BRIDGE_MEDIA_BYTES`), which the SDK turns into a `blob:` address. Call `URL.revokeObjectURL` when done; `mediaBlob(result)` gives the Blob.

The [bundle schema](schema/plugin_web_bundle.schema.json) and [bridge schema](schema/plugin_bridge.schema.json) are generated from `flare-im-plugin-sdk-protocol`; after a protocol change run `npm run gen` in `flare-im-plugin-web-sdk`.

Generate the namespaced Web client from a validated plugin manifest:

```sh
flare-plugin generate-web-client <plugin-dir>
flare-plugin generate-web-client <plugin-dir> --check
```

Import the named functions from `sdk/web/generated/client.ts` and pass the connected bridge client. The generated GET request builders can be passed to `client.api.batch`. Sealed functions call `client.sealed.run` without exposing the confidential input or allocating a command ID in the page. `--check` verifies drift without writing. Use `--manifest` to point the generator at an exported platform manifest. The mock host uses that manifest via its `pluginManifest` option.
