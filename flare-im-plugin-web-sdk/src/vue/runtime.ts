// Vue integration for a Web bundle that uses its own component library.
import { type App, type Component, type InjectionKey, type Ref, createApp, inject, onScopeDispose, ref, shallowRef, watch } from "vue";
import { PluginHttpError } from "../api";
import { type ConnectOptions, type RequestOptions, type FlareBridgeClient, FlareBridgeError, connect } from "../bridge";
import type { BridgeTheme, HelloResult, RevokeReason } from "../types.gen";

export interface FlareContext {
  client: FlareBridgeClient;
  hello: HelloResult;
  theme: Ref<BridgeTheme>;
  locale: Ref<string>;
  visible: Ref<boolean>;
  /** Set when the host is about to close this opening (`lifecycle.revoked`). */
  revoked: Ref<RevokeReason | null>;
}

export const FLARE_CONTEXT: InjectionKey<FlareContext> = Symbol("flare-plugin-context");

/**
 * A page opening sits inside the host's navigation bar: the host draws the title and the back key, so the bundle
 * draws neither and hands its title over. A component library finds this under the shared `Symbol.for` key without
 * depending on the SDK (the Flare Kit's `FlarePluginScreen` and `FlarePluginPage` do).
 */
export interface FlareHostChrome {
  setTitle(title: string): void;
}

export const FLARE_HOST_CHROME: InjectionKey<FlareHostChrome> = Symbol.for("flare.plugin.hostChrome");

function hostChrome(client: FlareBridgeClient): FlareHostChrome | undefined {
  if (client.context.presentation !== "page") return undefined;
  const titled = client.context.methods.includes("ui.setTitle");
  let last = "";
  return {
    setTitle(title) {
      const value = title.trim();
      if (!titled || !value || value === last) return;
      last = value;
      void client.ui.setTitle(value).catch(() => { last = ""; });
    },
  };
}

/** The Vue plugin that provides the context; `app.use(createFlare(client))`. */
export function createFlare(client: FlareBridgeClient) {
  const hello = client.context;
  const context: FlareContext = {
    client,
    hello,
    theme: shallowRef(client.theme ?? hello.theme),
    locale: ref(client.locale ?? hello.locale),
    visible: ref(true),
    revoked: ref(null),
  };
  const stops = [
    client.on("theme.changed", (theme) => (context.theme.value = theme)),
    client.on("locale.changed", ({ locale }) => (context.locale.value = locale)),
    client.on("visibility.changed", ({ visible }) => (context.visible.value = visible)),
    client.on("lifecycle.revoked", ({ reason }) => (context.revoked.value = reason)),
  ];
  return {
    install(app: App) {
      app.provide(FLARE_CONTEXT, context);
      const chrome = hostChrome(client);
      if (chrome) app.provide(FLARE_HOST_CHROME, chrome);
      app.config.globalProperties.$flare = client;
      const unmount = app.unmount.bind(app);
      app.unmount = () => {
        for (const stop of stops) stop();
        unmount();
      };
    },
  };
}

export function useFlare(): FlareContext {
  const context = inject(FLARE_CONTEXT);
  if (!context) throw new FlareBridgeError("not_ready");
  return context;
}

export interface QueryState<T> {
  data: Ref<T | undefined>;
  error: Ref<PluginHttpError | undefined>;
  loading: Ref<boolean>;
  refresh: () => Promise<void>;
}

/**
 * Runs a query operation now, again when `input` changes, and on `catalog.changed`. The last
 * answer wins; an earlier one still in flight is dropped.
 */
export function useFlareQuery<T = unknown>(
  query: string | ((options: RequestOptions) => Promise<T>),
  input: () => Record<string, unknown> = () => ({}),
): QueryState<T> {
  const { client } = useFlare();
  const data = shallowRef<T>();
  const error = shallowRef<PluginHttpError>();
  const loading = ref(false);
  let generation = 0;
  let controller: AbortController | undefined;
  const refresh = async () => {
    const mine = ++generation;
    controller?.abort();
    controller = new AbortController();
    loading.value = true;
    try {
      const options = { signal: controller.signal };
      const result = typeof query === "string" ? await client.api.get<T>(query, { query: input() }, options) : await query(options);
      if (mine === generation) {
        data.value = result;
        error.value = undefined;
      }
    } catch (failure) {
      if (mine === generation) {
        error.value = failure instanceof PluginHttpError ? failure : new PluginHttpError(500, "internal", "Plugin query failed", false);
      }
    } finally {
      if (mine === generation) loading.value = false;
    }
  };
  watch(input, refresh, { deep: true, immediate: true });
  const stop = client.on("catalog.changed", () => void refresh());
  onScopeDispose(() => {
    stop();
    controller?.abort();
  });
  return { data, error, loading, refresh };
}

/** Connects, installs the context and mounts `root`. Rejects when no host answers. */
export async function mountFlareApp(
  root: Component,
  selector: string | Element = "#app",
  options: ConnectOptions = {},
): Promise<{ app: App; client: FlareBridgeClient }> {
  const client = await connect(options);
  const app = createApp(root);
  app.use(createFlare(client));
  app.mount(selector);
  return { app, client };
}

