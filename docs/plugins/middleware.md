# 路由中间件（独立版）

路由插件包通过 `manifest.json` 声明 `builtin.*` 实例与 provider preset，清单结构见
`src-tauri/src/models/plugin.rs`。应用插件（`packages/tauri-plugin-runtime`）是另一套系统，
两者不能互相覆盖配置。

## 阶段

- `request.transform`：改写发出前的请求；允许 `continue`、`log`、`http.fetch`。
- `response.transform`：改写返回内容；允许 `redact`、`log`。
- `recovery.decide`：决定重试、冷却或故障转移；允许 `retry`、`cooldown`、`failover`、`continue`。

## 能力与效果

宿主只授予显式声明的能力：`log`、`http.fetch`、`config.read`、`config.write`、`metrics.read`。
`credentials.*`、`fs.*`、`process.exec`、`env.read` 永远被拒绝。每次 hook 最多 16 个 effect、
载荷上限 256 KiB；拒绝时返回空结果且不执行任何 effect。效果审计只写元数据，不写原值。

## 内置实例

可用实例由 `src-tauri/src/services/builtin_plugins.rs` 的目录定义；未知 `builtin.*` id 会在
流水线校验时被拒绝。当前版本以 Rust 规则实现内置行为，不加载插件包中的 `middleware.js`。

## 示例

`examples/middleware/failure-rules.json` 是 recovery 阶段可声明的规则样例。
