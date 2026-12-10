import type { HttpBinding, HttpMethod, PluginHttpError, PluginHttpResult } from '../src/types.gen';

export type PluginHttpRoute = HttpBinding & { operation: string };
export type PluginHttpMockHandler = (
  input: Record<string, unknown>,
  context: { method: HttpMethod; commandId?: string; idempotencyKey?: string },
) => unknown;

export declare function mockHttp(
  params: unknown,
  commandId: unknown,
  locale: string,
  fault: 'none' | 'offline' | 'timeout' | 'unauthenticated' | 'revoked',
  routes: readonly PluginHttpRoute[],
  errors: readonly { code: string; status: number; messages: Record<string, string>; retryable: boolean }[],
  handlers: Record<string, PluginHttpMockHandler>,
): Promise<{ result: PluginHttpResult } | { error: PluginHttpError }>;
