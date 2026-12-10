export { PluginHttpError, type PluginHttpOptions, type PluginRead } from "./api";
export { pluginErrorCode, pluginFailure } from "./feedback";
export {
  BRIDGE_CONCURRENT_OPERATIONS,
  DEFAULT_TIMEOUT_MS,
  FlareBridgeClient,
  FlareBridgeError,
  HELLO_TIMEOUT_MS,
  MAX_BRIDGE_ENVELOPE_BYTES,
  MAX_BRIDGE_MEDIA_BYTES,
  MAX_BRIDGE_PEOPLE,
  SDK_VERSION,
  api,
  connect,
  errorFromWire,
  isBridgeError,
  isHttpsUrl,
  mediaBlob,
  type ConnectOptions,
  type RequestOptions,
} from "./bridge";
export { applyLocale, applyTheme, themeVariables, variableName, DARK_THEME_VARIABLES, LIGHT_THEME_VARIABLES } from "./theme";
export { detectTransport, decodeIncoming, type BridgeTransport, type Receive } from "./transport";
export * from "./types.gen";
