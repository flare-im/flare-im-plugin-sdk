import type { RequestOptions } from "./bridge";
import type { HttpMethod, PluginBatchGet, PluginBatchParams, PluginBatchResult, PluginHttpParams, PluginHttpResult } from "./types.gen";

type QueryOptions = Pick<PluginHttpParams, "query">;
export type PluginHttpOptions = Pick<PluginHttpParams, "body" | "idempotencyKey">;
export type PluginRead<T = unknown> = PluginBatchGet & { readonly resultType?: T };
type ReadResults<Requests extends readonly PluginRead[]> = {
  [Index in keyof Requests]: Requests[Index] extends PluginRead<infer Result> ? Result : never;
};

export class PluginHttpError extends Error {
  constructor(
    readonly status: number,
    readonly code: string,
    message: string,
    readonly retryable: boolean,
  ) {
    super(message);
    this.name = "PluginHttpError";
  }
}

function readBody<T>(result: PluginHttpResult | undefined): T {
  if (!result || !Number.isInteger(result.status) || result.status < 200 || result.status > 299 || !Object.hasOwn(result, "body")) {
    throw new PluginHttpError(502, "invalid_envelope", "Invalid plugin response", false);
  }
  const body = JSON.stringify(result.body);
  if (body === undefined || new TextEncoder().encode(body).length > 2 * 1024 * 1024) {
    throw new PluginHttpError(413, "payload_too_large", "Plugin response exceeds the size limit", false);
  }
  return result.body as T;
}

export function createPluginApi(
  send: (request: PluginHttpParams, transport?: RequestOptions) => Promise<PluginHttpResult>,
  sendBatch: (request: PluginBatchParams, transport?: RequestOptions) => Promise<PluginBatchResult>,
) {
  function verb<Options extends PluginHttpOptions | QueryOptions>(method: HttpMethod) {
    return async <T = unknown>(path: string, options?: Options, transport?: RequestOptions): Promise<T> => {
      return readBody<T>(await send({ ...options, method, path }, transport));
    };
  }

  return {
    get: verb<QueryOptions>("GET"),
    head: verb<QueryOptions>("HEAD"),
    post: verb<PluginHttpOptions>("POST"),
    put: verb<PluginHttpOptions>("PUT"),
    patch: verb<PluginHttpOptions>("PATCH"),
    delete: verb<PluginHttpOptions>("DELETE"),
    read: async <T>({ path, query }: PluginRead<T>, transport?: RequestOptions): Promise<T> =>
      readBody<T>(await send({ method: "GET", path, query }, transport)),
    async batch<const Requests extends readonly PluginRead[]>(requests: Requests, transport?: RequestOptions): Promise<ReadResults<Requests>> {
      const result = await sendBatch({ requests: requests.map(({ path, query }) => ({ path, query })) }, transport);
      if (!Array.isArray(result?.results) || result.results.length !== requests.length) {
        throw new PluginHttpError(502, "invalid_envelope", "Invalid plugin batch response", false);
      }
      return result.results.map(item => {
        if (item && typeof item === "object" && "error" in item) {
          const error = item.error;
          if (!error || !Number.isInteger(error.status) || error.status < 400 || error.status > 599 ||
              typeof error.code !== "string" || typeof error.message !== "string" || typeof error.retryable !== "boolean") {
            throw new PluginHttpError(502, "invalid_envelope", "Invalid plugin batch error", false);
          }
          const { code, status, message, retryable } = error;
          throw new PluginHttpError(status, code, message, retryable);
        }
        return readBody(item?.result);
      }) as ReadResults<Requests>;
    },
  };
}
