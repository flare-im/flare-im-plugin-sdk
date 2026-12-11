# Flare 插件 DevKit

[English](README.md) · 简体中文

Flare IM 插件的开发者 SDK，适用于 gRPC 和 WebAssembly 插件：`flare-plugin` 命令、插件公共骨架、插件协议、Web SDK，以及 Manifest schema 和示例模板。插件与 Core 共同链接的 Apache-2.0 宿主接入库和受限的服务端 WASM 运行时在 [flare-im-plugin-runtime](https://github.com/flare-im/flare-im-plugin-runtime)。

- [插件开发指南](https://github.com/flare-im/flare-im-plugin-runtime/blob/main/flare-im-plugin-host/docs/build-your-own-plugin.md)介绍 gRPC 或 WASM 的开发入口。
- [Echo 示例](https://github.com/flare-im/flare-im-plugin-runtime/blob/main/flare-im-plugin-host/examples/echo_plugin.rs)演示宿主契约。
- [Manifest schema](schema/) 和[模板](template/)用于校验和生成插件声明。

## flare-plugin 命令

从本仓安装：

```sh
cargo install --path flare-im-plugin-cli
```

| 命令 | 作用 |
|---|---|
| `flare-plugin new plugin acme.poll` | 生成 `acme.poll/`，含 Manifest、README 和更新日志 |
| `flare-plugin new plugin acme.bulletin --pages both` | 生成可运行的插件以及独立的 Vue App 页和管理页 |
| `flare-plugin new plugin acme.bulletin --pages both --read-from acme.directory` | 加入委托读取 `acme.directory.facts` 的内网 gRPC 示例。由应用配置 `useServiceMessage` 开启 |
| `flare-plugin new metaservice acme.directory --pages none` | 生成可供其他插件委托调用的元服务。两种项目都可选 `none`、`app`、`admin` 或 `both` |
| `flare-plugin new hook spam-filter` | 在 `spam-filter/` 生成 `pre_send` Hook 服务 |
| `flare-plugin check <dir>` | 校验 `manifest.json`，输出警告和推导出的插件类型 |
| `flare-plugin pack <dir> [--server <程序>] --key <file> --key-id <id>` | 把服务端程序（linux x86-64 构建或 wasm 模块）放进 `server/plugin`，把它的摘要写进 Manifest 的 `artifact`，签名 Manifest，写出可复现的 `.fpkg` |
| `flare-plugin publish <file> --url <控制台> --token <令牌>` | 把包上传到平台 |
| `flare-plugin dev <dir> --app <id> --url <Core 管理地址> --token <令牌>` | 将单独启动的本机进程登记到开发应用，`manifest.json` 变化后重新登记。默认 `--process` 使用回环 HTTP，插件进程需设置 `product.allow_insecure_local = true` 并绑定回环 IP。`--vocabulary 1` 预览旧版客户端。 |
| `flare-plugin bundle build <Web 工程> [--plugin <dir>]` | 跑 Web 工程的构建，再按平台的 Web 包规则检查产物 |
| `flare-plugin bundle verify <dist 或 file.fwb> [--plugin <dir>]` | 检查构建产物或打好的包；带插件目录时还核对操作、宿主能力和 Manifest 里声明的摘要 |
| `flare-plugin bundle pack <dist> --plugin <dir>` | 写出可复现的 `.fwb`，把摘要和大小写进 Manifest 的 `webBundles`；之后再用 `flare-plugin pack` 签名 |

`--key` 接收 PKCS#8 PEM 格式的 Ed25519 私钥。`--token` 也读 `FLARE_PLUGIN_TOKEN`，这样令牌不会进 shell 历史。

## Web 包

插件界面大多是声明式的：Manifest 里的块、输入和动作，由设计库在各端画出来。块表达不了的页面、卡片的“查看全部”详情或“+”表单，可以做成 Web 包：一组审核过的静态文件，在自己的源里沙箱运行，没有 Cookie、不能联网、拿不到宿主对象，只能经桥访问宿主。消息卡片本身仍是声明式的。

- 从 [template/web-bundle](template/web-bundle/) 开始。`@flareim/plugin-sdk-web` 的主入口提供框架无关的 TypeScript 桥客户端。原生 JS/TS、React、Vue 和 Svelte 都可使用 `connect()`，再通过同一客户端调用 `client.device`、`client.plugin`、`client.ui`、`client.storage` 和订阅事件。Vue 项目可从 `@flareim/plugin-sdk-web/vue` 使用 `useFlare()`。SDK 还提供主题变量、Web Components 和 Vite 预设 `defineFlareBundleConfig`。
- `vite` 在 `/__flare/` 提供模拟宿主，按引擎的顺序检查信封、权限和限速；`dev-mocks.mjs` 里的处理函数回答查询和命令，也可以转发到实验栈。
- 包里的 `bundle.json` 写入口、桥版本、桥权限（`plugin.http`、`ui.navigate`、`ui.openExternal`、`people.resolve`、`media.read`、`storage`、`clipboard`）、要调的 Manifest 操作（不能是瞬时操作）和要用的宿主能力。实际授予的是 `bundle.json` 与应用批准的交集。
- 限制：压缩后 10 MiB、解开 20 MiB、512 个文件、单个 4 MiB；路径小写；类型只有入口 html、js、css、json、woff2、png、svg、webp。入口不能有内联或外部脚本、事件属性和 `javascript:` 地址。预设遇到 `eval`、`new Function` 或外部 `import()` 时构建失败。
- 在 Manifest 的 `clientExtensions.webBundles` 里声明包，并由一个贡献变体打开它，后面跟一个声明式的后备变体。`flare-plugin bundle pack` 填摘要和大小。
- 平台人员上传 `.fwb`，另一位审核员批准后应用才能申请这个版本。撤回会关闭已经打开的页面，对这个版本是最终的。
- 宿主从 Web 端 Chromium 111、Firefox 115、Safari 16，Android System WebView 111 和 iOS 16 起提供 Web 包；更旧的宿主和关闭了 Web 包的部署拿到声明式变体。页面先读声明式页面，回答带 `bundle: true` 时才切到 Web 包，打不开就留在声明式页面。
- `client.media.read(fileId)` 返回 `{url: "blob:…", contentType, size}`：宿主经桥回最大 4 MiB（`MAX_BRIDGE_MEDIA_BYTES`）的 `data:` 地址，SDK 转成 `blob:` 地址；用完调 `URL.revokeObjectURL`，`mediaBlob(result)` 取 Blob。

[包 schema](schema/plugin_web_bundle.schema.json) 和[桥 schema](schema/plugin_bridge.schema.json) 由 `flare-im-plugin-sdk-protocol` 生成；协议变了之后在 `flare-im-plugin-web-sdk` 里运行 `npm run gen`。

## 构建

将 `flare-im-plugin-runtime`、`flare-im-core-protocol-grpc` 和 `flare-im-server-runtime` 并列检出（`flare-im-plugin-sdk` 建在 `flare-im-plugin-runtime` 的宿主接入库之上），并安装 `protoc`。

```sh
cargo test --workspace
```

本地与 CI 使用公开源码依赖。发布时用流水线产出的摘要和签名引用替换示例 Manifest 的占位值，`flare-plugin check` 在替换前会一直警告。

用已通过校验的 Manifest 生成 Web 类型客户端：

```sh
flare-plugin generate-web-client <插件目录>
flare-plugin generate-web-client <插件目录> --check
```

从 `sdk/web/generated/client.ts` 导入具名函数。生成器覆盖可直接调用的 HTTP 路由，使用操作的输入和输出 Schema。`--check` 校验漂移。模拟宿主的 `pluginManifest` 配置读取同一份清单。
