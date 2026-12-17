# 路由中间件（独立版）

中间件用于修改请求、处理响应或提出故障恢复建议。若还要注册供应商、提供账号模板或查询余额，请看 [Provider API v1](provider-api.md)。这两种声明可以放在同一个 `plugin.json` 中，但插件包不能替账号授权。`packages/tauri-plugin-runtime` 管理的是另一类应用插件。

## 本地安装与验证

1. 从下表选一个示例。先阅读 `plugin.json` 和 `middleware.js`，再用桌面版「插件」中的本地文件夹安装入口选择包含这两个文件的目录。不要选择上一级目录。Web 端不接收服务器文件夹路径，URL 安装仅支持 V1 数据包，不能下载可执行脚本或 V2 包。
2. V1 示例安装后可用；V2 供应商包默认停用。核对来源、脚本和权限再启用。重新安装 V2 包须重新确认，账号的专属查询还需单独授权。停用或卸载不会删除账号的处理链配置。
3. 编辑测试账号，在「请求处理」中选择对应方向，必要时切到高级模式。添加实例、调整顺序、保存，然后用受控测试上游验证。通道透传或实例关闭时不运行该实例。普通模式和高级模式编辑同一条处理链。

| 本地示例 | 阶段 | 验证方法 |
|---|---|---|
| [请求头](../../examples/middleware/request-header/README.md) | `request.transform` | 检查测试上游是否收到 `x-ai-switch-example: docs` |
| [响应转换](../../examples/middleware/response-transform/README.md) | `response.transform` | 返回带顶层 `debug` 的 JSON，检查只有该字段被移除 |
| [自定义错误重试](../../examples/middleware/retry-on-custom-error/README.md) | `recovery.decide` | 在输出正文前返回 `TEMP_BUSY`，核对重试次数 |
| [账号故障处理](../../examples/middleware/account-health/README.md) | `recovery.decide` | 用分类失败响应核对冷却或异常状态，不重复启用同用途的内置插件 |

[旧规则样例](../../examples/middleware/failure-rules.json)演示恢复动作，不是可安装的目录。运行 `pnpm middleware:docs:test` 可检查示例清单、脚本入口与说明链接；实际宿主执行由 Rust 的 `installed_pack_`、`provider_tests::` 等用例覆盖。

## 脚本边界

- 主清单为 `plugin.json`，独立版也能读取旧的 `manifest.json`。`contributes.middleware.file` 指向 `middleware.js`，实例 ID 为 `pack:<包名>`。内置 `builtin.*` 由宿主提供，账号配置不能替换脚本。声明方向、阶段、hook 和能力时请以示例及 `src-tauri/src/services/plugin_contract.rs` 为准。
- `onRequest`、`onRequestHeaders`、`onResponse`、`onResponseHeaders` 和 `onStreamEvent` 按声明参与对应阶段；`policy` 和 `onFailure` 提出策略或恢复建议，宿主检查权限、预算及终止条件。`onComplete` 和 `onFailure` 的账号事件可返回下文列出的持久化动作。
- 每个脚本最多 256 KiB，使用有时限、栈和内存限制的 QuickJS 环境。每次 hook 最多 16 次受控宿主调用。V2 初始化不能联网或写诊断；账号之间、不同调用之间不共享脚本变量。更新包不会把新默认值覆盖到已保存的 V2 实例上。
- 不能申请 `credentials.*`、`fs.*`、`process.exec`、`env.read` 或任意网络访问。受限图片读取与供应商专属请求是两种独立能力；不能用中间件获取账号密钥。诊断仅记录元数据，不保存脚本传入的日志正文。

## 每次尝试结束时的账号事件

在 `contributes.middleware.descriptor.hooks` 声明 `onComplete` 或 `onFailure`，并按需声明 `capabilities`。宿主按请求、响应、恢复的顺序取已启用且非透传的实例；同一包只取第一个生效实例的配置。无论是否开启活动跟踪，每次尝试都有独立的 `ctx.event_id`，不采用客户端传入的追踪标识。`ctx.plugin_id` 是当前包，`ctx.phase` 是钩子名，`ctx.config` 是实例配置。

- 成功：常规健康恢复后调用 `onComplete(event, ctx)`。`event` 提供 `phase: "account_event"`、`success: true`、`status` 和从 1 开始的 `attempt`，不提供成功正文。
- 失败：`onFailure` 可能在多个阶段运行。只有 `event.phase === "account_event"` 才能提交下表的写入。此时 `success` 为 `false`，另有失败信息；没有 HTTP 响应时 `status` 为 `null`。本次写入在下一次重试前结算。
- 流式请求收到响应头不代表成功。流结束或中断时按实际上游账号分段结算；换号续写不会把第二段结果写入第一个账号的状态。SaaS 等限定账号范围的转发不派发本地账号事件。

| 能力 | 账号事件中的接口及范围 |
| --- | --- |
| `account.read` | `host.accounts.snapshot(ctx)` 读取当前账号的 ID、状态、临时失败次数、冷却截止时间和最近失败消息，不包含账号配置或密钥。 |
| `account.write` | `host.accounts.update({status, cooldown_seconds})` 可选填 `ok` / `error` 及 0–86400 秒冷却；`host.accounts.recordSuccess()` 清除账号失败计数、语义连击和冷却。均不能改变暂停或已撤销账号。 |
| `state.read` | `host.state.get(ctx, key)` 读取当前账号、当前插件的 JSON 状态，不能读取其他插件或供应商任务授权。 |
| `state.write` | `host.state.set(key, value)` 保存 JSON；`host.state.increment(key, amount)` 原子累加整数，默认加 1，单次增量绝对值不超过 1,000,000。键为 1–128 字节，每条状态动作序列化后不超过 64 KiB。 |

例如，只统计尝试次数的插件可声明两个钩子和 `state.write`：

```js
function onFailure(event, ctx) {
  if (event.phase !== "account_event") return null;
  return { actions: [host.state.increment("failed")] };
}
function onComplete(event, ctx) {
  return { actions: [host.state.increment("completed")] };
}
```

SDK 只构造命令。每次最多返回 32 条，任何越权、未知选项、目标覆盖或阶段错误都会拒绝整批。每个插件的状态、账号变更和回执在同一事务提交；后续插件可以读到前面的账号变更，覆盖同一字段时诊断只记插件和字段名。每个账号保留最近 4096 条普通回执用于去重，不清理供应商任务回执。脚本异常或写入失败不改变上游响应。停用、重装、移除实例或归档账号后，旧绑定不能提交。

恢复阶段不接受上述持久化动作。`before_output` 决定是否重试、换号或停止，`request_recovery` 可返回请求替换，`stream` 可申请续写。`host.accounts.recordFailure()` 只在 `account_failure` 阶段提交宿主健康结算参数，不能在 `account_event` 再记一次宿主失败。自定义计数请用插件私有状态。
