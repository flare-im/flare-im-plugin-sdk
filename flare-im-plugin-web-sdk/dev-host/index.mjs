// The local mock host, served by `vite` at /__flare/ (development only).
//
// The page frames the bundle the way the Web host does (`sandbox="allow-scripts allow-forms"`,
// opaque origin, postMessage), answers the bridge itself and checks every call against
// `bundle.json`: the handshake first, the bridge version, the method, the permission, the
// operation, the envelope size and the rate limits, with the protocol's error codes.
//
// `plugin.query`, `plugin.command`, `people.resolve`, `media.read` and `host.capability` are
// answered by the project's mocks module (default `dev-mocks.mjs`, or `.ts`), run in Node by
// Vite. A handler may call a lab Core itself to answer with real data.
//
//   export default {
//     hello: { pluginId: "acme.board", contributionId: "acme.page.board", arguments: {} },
//     query: { "acme.board.get": async (input, context) => ({ columns: [] }) },
//     command: { "acme.board.move": async (input) => ({ ok: true }) },
//     people: async (userIds) => userIds.map((userId) => ({ userId, displayName: userId })),
//     media: async (fileId) => ({ url: "data:image/png;base64,…" }),
//     capability: async (name, params) => ({}),
//   };
//
// A handler that throws `{ pluginCode: "board.locked" }` (or an Error with `pluginCode`)
// answers `operation_failed` with that plugin code.
import { existsSync, readFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const here = dirname(fileURLToPath(import.meta.url));
const PREFIX = "/__flare/";
const STATIC = {
  "": ["host.html", "text/html; charset=utf-8"],
  "host.js": ["host.js", "text/javascript; charset=utf-8"],
  "host.css": ["host.css", "text/css; charset=utf-8"],
};
const PLUGIN_CODE = /^[A-Za-z0-9_.-]{1,64}$/;
// The production CSP (design 8.5) with what Vite's dev server needs: injected <style> tags and
// the HMR socket. The framed document has an opaque origin, where 'self' matches nothing, so the
// dev server's origin is named. `fetch` to anything else still fails, as it will in a host.
function devCsp(host) {
  const origin = `http://${host}`;
  return [
    "default-src 'none'",
    `script-src ${origin}`,
    `style-src ${origin} 'unsafe-inline'`,
    `img-src ${origin} blob: data:`,
    `font-src ${origin}`,
    "media-src blob:",
    `connect-src ${origin} ws://${host}`,
    "frame-src 'none'",
    "worker-src 'none'",
    "object-src 'none'",
    "form-action 'none'",
    "base-uri 'none'",
  ].join("; ");
}

function readJson(path) {
  return JSON.parse(readFileSync(path, "utf8"));
}

function body(req) {
  return new Promise((resolve, reject) => {
    let size = 0;
    const chunks = [];
    req.on("data", (chunk) => {
      size += chunk.length;
      if (size > 256 * 1024) {
        reject(new Error("request too large"));
        req.destroy();
      } else chunks.push(chunk);
    });
    req.on("end", () => resolve(Buffer.concat(chunks).toString("utf8")));
    req.on("error", reject);
  });
}

function send(res, status, type, content) {
  res.statusCode = status;
  res.setHeader("Content-Type", type);
  res.setHeader("Cache-Control", "no-store");
  res.end(content);
}

/**
 * @param {import("./index").FlareDevHostOptions} [options]
 */
export function flareDevHost(options = {}) {
  let root = process.cwd();
  let server;

  async function mocks() {
    const candidates = options.mocks ? [options.mocks] : ["dev-mocks.mjs", "dev-mocks.js", "dev-mocks.ts"];
    for (const candidate of candidates) {
      const path = join(root, candidate);
      if (existsSync(path)) return (await server.ssrLoadModule(path)).default ?? {};
    }
    return {};
  }

  function config() {
    const bundle = readJson(join(root, options.manifest ?? "bundle.json"));
    const methods = readJson(join(here, "bridge-methods.gen.json"));
    return {
      bundle: { entry: "index.html", permissions: [], operations: [], capabilities: [], locales: [], ...bundle },
      methods,
      // What the application approved and the catalog authorizes; defaults to everything asked for.
      approvedPermissions: options.approvedPermissions ?? null,
      queryOperations: options.queryOperations ?? null,
      transientOperations: options.transientOperations ?? [],
      hostCapabilities: options.hostCapabilities ?? null,
      hello: options.hello ?? {},
    };
  }

  async function call(method, params) {
    const handlers = await mocks();
    const reply = (result) => ({ result: result ?? null });
    try {
      switch (method) {
        case "plugin.query":
        case "plugin.command": {
          const table = method === "plugin.query" ? handlers.query : handlers.command;
          const handler = table?.[params.operation];
          if (typeof handler !== "function") return { error: { code: "operation_failed", pluginCode: "dev.no_mock" } };
          return reply({ data: (await handler(params.input ?? {}, { method, commandId: params.commandId })) ?? null });
        }
        case "people.resolve": {
          const people = handlers.people ? await handlers.people(params.userIds) : params.userIds.map((userId) => ({ userId, displayName: userId }));
          return reply({ people });
        }
        case "media.read":
          if (!handlers.media) return { error: { code: "not_found" } };
          return reply(await handlers.media(params.fileId));
        case "host.capability":
          if (!handlers.capability) return { error: { code: "unavailable" } };
          return reply(await handlers.capability(params.name, params.params));
        case "hello":
          return reply(handlers.hello ?? {});
        default:
          return { error: { code: "method_not_found" } };
      }
    } catch (failure) {
      const pluginCode = failure && typeof failure.pluginCode === "string" && PLUGIN_CODE.test(failure.pluginCode) ? failure.pluginCode : undefined;
      if (!pluginCode) server.config.logger.error(`[flare dev host] ${method}: ${failure?.stack ?? failure}`);
      return { error: { code: pluginCode ? "operation_failed" : "internal", pluginCode } };
    }
  }

  return {
    name: "flare-plugin-dev-host",
    apply: "serve",
    config() {
      // The framed document has an opaque origin and asks for every module with `Origin: null`.
      return {
        server: {
          cors: { origin: [/^https?:\/\/(?:localhost|127\.0\.0\.1|\[::1\])(?::\d+)?$/, "null"] },
        },
      };
    },
    configResolved(resolved) {
      root = resolved.root;
    },
    configureServer(devServer) {
      server = devServer;
      devServer.middlewares.use(async (req, res, next) => {
        const url = new URL(req.url ?? "/", "http://localhost");
        if (url.pathname.startsWith(PREFIX)) {
          const name = url.pathname.slice(PREFIX.length);
          try {
            if (name === "config.json") return send(res, 200, "application/json", JSON.stringify(config()));
            if (name === "call" && req.method === "POST") {
              const { method, params } = JSON.parse(await body(req));
              return send(res, 200, "application/json", JSON.stringify(await call(method, params ?? {})));
            }
            const file = STATIC[name];
            if (file) return send(res, 200, file[1], readFileSync(join(here, file[0])));
            return send(res, 404, "text/plain", "not found");
          } catch (failure) {
            return send(res, 500, "text/plain", String(failure?.message ?? failure));
          }
        }
        if (options.csp !== false && (url.pathname === "/" || url.pathname.endsWith(".html"))) {
          const host = /^[A-Za-z0-9.:[\]-]+$/.test(req.headers.host ?? "") ? req.headers.host : "localhost";
          res.setHeader("Content-Security-Policy", devCsp(host));
        }
        next();
      });
      devServer.httpServer?.once("listening", () => {
        const address = devServer.httpServer.address();
        const port = typeof address === "object" && address ? address.port : devServer.config.server.port;
        devServer.config.logger.info(`  Flare dev host: http://localhost:${port}${PREFIX}`);
      });
    },
  };
}
