// Vue wrappers for the SDK’s Web Components.
import { defineComponent, h, inject, type PropType } from "vue";
import "../components";
import type { SegmentOption } from "../components/segmented";
import { FLARE_CONTEXT, type FlareContext } from "./runtime";

export * from "./runtime";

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

export { FlareBridgeClient, FlareBridgeError, connect } from "../bridge";
