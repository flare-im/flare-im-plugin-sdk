import { mountFlareApp } from "@flare-im/plugin-sdk-web/vue";

import App from "./App.vue";
import "./app.css";

mountFlareApp(App, "#app").catch((error) => {
  // Outside a host (or a host that does not answer) there is nothing to show but this.
  document.getElementById("app")!.textContent = `Not opened by a Flare host (${error.code ?? error})`;
});
