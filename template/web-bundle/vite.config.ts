import vue from "@vitejs/plugin-vue";
import { defineFlareBundleConfig, flareVueOptions } from "@flare-im/plugin-web-sdk/vite";

// The preset fixes base, output names, Vue's runtime build and the bundle checks; `vite` serves
// the mock host at /__flare/ with the answers in dev-mocks.mjs.
export default defineFlareBundleConfig(
  { plugins: [vue(flareVueOptions)] },
  { devHost: { hello: { pluginId: "example.notice", contributionId: "example.notice.board" } } },
);
