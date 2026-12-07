// A thin Vue 3 layer over the bridge client and the Web Components.
//
//   import { mountFlareApp } from "@flare-im/plugin-sdk-web/vue";
//   mountFlareApp(App, "#app");
//
// Templates are compiled at build time (the CSP has no 'unsafe-eval'); the Vite preset keeps
// Vue on its runtime build and tells the compiler that `flare-*` tags are custom elements.
import {
  type App,
  type Component,
  type InjectionKey,
  type PropType,
  type Ref,
  createApp,
  defineComponent,
  h,
  inject,
  onScopeDispose,
  ref,
  shallowRef,
  watch,
} from "vue";

import { type ConnectOptions, FlareBridgeClient, FlareBridgeError, connect } from "../bridge";
import "../components";
import type { SegmentOption } from "../components/segmented";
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
  error: Ref<FlareBridgeError | undefined>;
  loading: Ref<boolean>;
  refresh: () => Promise<void>;
}

/**
 * Runs a query operation now, again when `input` changes, and on `catalog.changed`. The last
 * answer wins; an earlier one still in flight is dropped.
 */
export function useFlareQuery<T = unknown>(
  operation: string,
  input: () => Record<string, unknown> = () => ({}),
): QueryState<T> {
  const { client } = useFlare();
  const data = shallowRef<T>();
  const error = shallowRef<FlareBridgeError>();
  const loading = ref(false);
  let generation = 0;
  let controller: AbortController | undefined;
  const refresh = async () => {
    const mine = ++generation;
    controller?.abort();
    controller = new AbortController();
    loading.value = true;
    try {
      const result = await client.plugin.query<T>(operation, input(), { signal: controller.signal });
      if (mine === generation) {
        data.value = result;
        error.value = undefined;
      }
    } catch (failure) {
      if (mine === generation) {
        error.value = failure instanceof FlareBridgeError ? failure : new FlareBridgeError("internal");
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

const on = (value: boolean | undefined) => (value ? "" : undefined);

export const FlareButton = defineComponent({
  name: "FlareButton",
  props: {
    variant: { type: String as PropType<"primary" | "secondary" | "danger" | "text">, default: "secondary" },
    size: { type: String as PropType<"sm" | "md" | "lg">, default: "md" },
    disabled: Boolean,
    loading: Boolean,
    block: Boolean,
  },
  setup(props, { slots }) {
    return () =>
      h(
        "flare-button",
        { variant: props.variant, size: props.size, disabled: on(props.disabled), loading: on(props.loading), block: on(props.block) },
        slots.default?.(),
      );
  },
});

export const FlareTag = defineComponent({
  name: "FlareTag",
  props: { tone: { type: String as PropType<"neutral" | "primary" | "success" | "warning" | "error" | "info">, default: "neutral" } },
  setup(props, { slots }) {
    return () => h("flare-tag", { tone: props.tone }, slots.default?.());
  },
});

export const FlareListRow = defineComponent({
  name: "FlareListRow",
  props: {
    title: { type: String, required: true },
    subtitle: String,
    meta: String,
    avatarSrc: String,
    avatarName: String,
    chevron: Boolean,
    interactive: Boolean,
  },
  setup(props) {
    return () =>
      h("flare-list-row", {
        title: props.title,
        subtitle: props.subtitle,
        meta: props.meta,
        "avatar-src": props.avatarSrc,
        "avatar-name": props.avatarName,
        chevron: on(props.chevron),
        interactive: on(props.interactive),
      });
  },
});

export const FlareEmptyState = defineComponent({
  name: "FlareEmptyState",
  props: {
    title: { type: String, required: true },
    description: String,
    icon: { type: String as PropType<"inbox" | "search" | "error" | "offline" | "none">, default: "inbox" },
  },
  setup(props) {
    return () => h("flare-empty-state", { title: props.title, description: props.description, icon: props.icon });
  },
});

export const FlareSkeleton = defineComponent({
  name: "FlareSkeleton",
  props: { rows: { type: Number, default: 3 }, avatar: Boolean },
  setup(props) {
    return () => h("flare-skeleton", { rows: String(props.rows), avatar: on(props.avatar) });
  },
});

export const FlareAmount = defineComponent({
  name: "FlareAmount",
  props: {
    /** Minor units, as a string or a safe integer. */
    value: { type: [String, Number], required: true },
    scale: { type: Number, default: 2 },
    currency: String,
    locale: String,
    sign: { type: String as PropType<"auto" | "always" | "never">, default: "auto" },
    tone: { type: String as PropType<"neutral" | "positive" | "negative" | "signed">, default: "neutral" },
  },
  setup(props) {
    const { locale } = useFlareOptional();
    return () =>
      h("flare-amount", {
        value: String(props.value),
        scale: String(props.scale),
        currency: props.currency,
        locale: props.locale ?? locale?.value,
        sign: props.sign,
        tone: props.tone,
      });
  },
});

export const FlareAvatar = defineComponent({
  name: "FlareAvatar",
  props: { src: String, name: { type: String, default: "" }, size: { type: String as PropType<"sm" | "md" | "lg">, default: "md" } },
  setup(props) {
    return () => h("flare-avatar", { src: props.src, name: props.name, size: props.size });
  },
});

export const FlareSegmented = defineComponent({
  name: "FlareSegmented",
  props: {
    modelValue: { type: String, required: true },
    options: { type: Array as PropType<SegmentOption[]>, required: true },
    disabled: Boolean,
  },
  emits: { "update:modelValue": (value: string) => typeof value === "string" },
  setup(props, { emit }) {
    return () =>
      h("flare-segmented", {
        value: props.modelValue,
        // A DOM property, not an attribute: the element defines `options`.
        options: props.options,
        disabled: on(props.disabled),
        onChange: (event: CustomEvent<{ value: string }>) => emit("update:modelValue", event.detail.value),
      });
  },
});

function useFlareOptional(): Partial<FlareContext> {
  return inject(FLARE_CONTEXT, null) ?? {};
}

/** For `app.config.compilerOptions` or the Vue plugin's `template.compilerOptions`. */
export const isFlareCustomElement = (tag: string) => tag.startsWith("flare-");

export { FlareBridgeClient, FlareBridgeError, connect };
