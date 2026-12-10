const METHODS = new Set(["GET", "HEAD", "POST", "PUT", "PATCH", "DELETE"]);
const ID = /^[A-Za-z0-9_.:-]+$/;
const PARAMETER = /^\{([a-z][A-Za-z0-9]*)\}$/;
const LITERAL = /^[a-z0-9-]+$/;
const SEGMENT = /^(?:[A-Za-z0-9._~!'()*-]|%[a-fA-F0-9]{2})+$/;
const object = (value) => value !== null && typeof value === "object" && !Array.isArray(value);
const bytes = (value) => new TextEncoder().encode(JSON.stringify(value) ?? "").length;

const FAULTS = {
  offline: [503, "Offline", true],
  timeout: [504, "Plugin request timed out", true],
  unauthenticated: [401, "Session could not be restored", false],
  revoked: [403, "Plugin access was withdrawn", false],
};

const fail = (status, code, message, retryable = false) => ({ error: { status, code, message, retryable } });
const invalid = () => fail(400, "invalid_params", "Invalid plugin HTTP request");
const tooLarge = () => fail(413, "payload_too_large", "Plugin payload exceeds the size limit");

function pathParts(path) {
  if (typeof path !== "string" || path.length > 2048 || !path.startsWith("/")) return;
  const raw = path === "/" ? [] : path.slice(1).split("/");
  if (!raw.every((part) => SEGMENT.test(part))) return;
  try {
    const parts = raw.map(decodeURIComponent);
    if (parts[0] === "_flare" || parts.some((part) => /^[.]{1,2}$|[/\\\p{Cc}]/u.test(part))) return;
    return parts;
  } catch {
    return undefined;
  }
}

export function httpRoutes(manifest, bundle, options) {
  return (manifest.capabilities ?? []).flatMap(({ id, operations }) =>
    operations.flatMap((operation) => {
      const wireId = id + "." + operation.id;
      const route = operation.http;
      if (!route || (route.audience ?? "user") !== (options.audience ?? "user") ||
          operation.transient || operation.sealed || options.transientOperations?.includes(wireId) ||
          Object.hasOwn(options.sealedOperations ?? {}, wireId) || !bundle.operations?.includes(wireId) ||
          bundle.uploads?.some((slot) => slot.readOperation === wireId)) return [];
      return [{ ...route, operation: wireId }];
    }),
  );
}

function matchRoute(route, method, parts) {
  if (route.method !== method) return;
  const template = route.path === "/" ? [] : route.path.slice(1).split("/");
  if (template.length !== parts.length) return;
  const fields = [];
  for (const [index, segment] of template.entries()) {
    const parameter = PARAMETER.exec(segment);
    if (parameter) fields.push([parameter[1], parts[index]]);
    else if (!LITERAL.test(segment) || segment !== parts[index]) return;
  }
  return fields;
}

export async function mockHttp(params, commandId, locale, fault, routes, errors, handlers) {
  if (!object(params)) return invalid();
  const { method, path, body, query, idempotencyKey } = params;
  const read = method === "GET" || method === "HEAD";
  const parts = pathParts(path);
  if (!METHODS.has(method) || !parts ||
      Object.keys(params).some((field) => !["method", "path", "body", "query", "idempotencyKey"].includes(field)) ||
      (body != null && !object(body)) || (query != null && !object(query)) ||
      (read ? commandId != null || body != null || idempotencyKey != null
        : query != null || typeof commandId !== "string" || commandId.length > 64 || !ID.test(commandId)) ||
      (idempotencyKey != null && (typeof idempotencyKey !== "string" || idempotencyKey.length > 128 || !ID.test(idempotencyKey)))) {
    return invalid();
  }
  const matches = routes.flatMap((route) => {
    const parameters = matchRoute(route, method, parts);
    return parameters ? [{ route, parameters }] : [];
  });
  if (matches.length !== 1) return fail(404, "not_found", "Plugin route not found");
  const { route, parameters } = matches[0];
  if (bytes(body) > (route.maxBodyBytes ?? 64 * 1024) || bytes(query) > 64 * 1024) return tooLarge();
  const entries = [...parameters, ...Object.entries(query ?? {}), ...Object.entries(body ?? {})];
  if (new Set(entries.map(([name]) => name)).size !== entries.length) return invalid();
  const input = Object.fromEntries(entries);
  if (!read) {
    if (Object.hasOwn(input, "commandId") || Object.hasOwn(input, "idempotencyKey")) return invalid();
    entries.push(["commandId", commandId]);
    if (idempotencyKey != null) entries.push(["idempotencyKey", idempotencyKey]);
  }
  if (bytes(Object.fromEntries(entries)) > (route.maxBodyBytes ?? 64 * 1024)) return tooLarge();
  if (Object.hasOwn(FAULTS, fault)) {
    const [status, message, retryable] = FAULTS[fault];
    return fail(status, fault, message, retryable);
  }
  const handler = Object.hasOwn(handlers, route.operation) ? handlers[route.operation] : undefined;
  if (typeof handler !== "function") return fail(501, "unavailable", "No mock handler for this plugin route");
  try {
    const output = await handler(input, { method, commandId, idempotencyKey });
    const result = { status: 200, body: method === "HEAD" ? null : output ?? null };
    return bytes(result.body) > 2 * 1024 * 1024 ? tooLarge() : { result };
  } catch (error) {
    const declared = errors.find(({ code }) => code === error?.code);
    if (!declared) return fail(502, "operation_failed", "Plugin operation failed");
    const language = (locale ?? "").toLowerCase().split("-")[0];
    const messages = Object.entries(declared.messages);
    const find = (predicate) => messages.find(([tag]) => predicate(tag.toLowerCase()))?.[1];
    const message = find((tag) => tag === locale?.toLowerCase())
      ?? find((tag) => tag.split("-")[0] === language)
      ?? [...messages].sort(([a], [b]) => a < b ? -1 : Number(a > b))[0][1];
    return fail(declared.status, declared.code, message, declared.retryable);
  }
}
