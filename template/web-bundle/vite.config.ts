import vue from "@vitejs/plugin-vue";
import { defineFlareBundleConfig, flareVueOptions } from "@flareim/plugin-sdk-web/vite";

// The preset fixes base, output names, Vue's runtime build and the bundle checks; `vite` serves
// the mock host at /__flare/ with the answers in dev-mocks.mjs.
export default defineFlareBundleConfig(
  { plugins: [vue(flareVueOptions)] },
  { devHost: { pluginManifest: "../platform-plugin.template.json", hello: { pluginId: "example.notice", contributionId: "example.notice.board" } } },
);
