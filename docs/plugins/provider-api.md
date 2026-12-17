# Provider API v1：供应商声明与专属查询

本文描述 `schema_version: 2` 插件中 `contributes.providers[]` 的公开契约。Provider 是**当前账号 API 凭据的身份和功能模板**，不是全局账号配置，也不是 Magpie/Node 插件运行时。清单和脚本都由宿主校验；插件不能直接 `fetch`、读取其他账号、调用 Node/Tauri、启动进程或修改网关。

## 最小声明式包

最简单的中转站只声明域名、预设和可复用的宿主驱动，不需要 `provider.js`：

```json
{
  "schema_version": 2,
  "id": "relay-demo",
  "version": "1.0.0",
  "name": "Relay Demo",
  "description": "声明式中转站示例",
  "author": "Example Author",
  "license": "MIT",
  "contributes": {
    "providers": [{
      "id": "main",
      "label": "Relay Demo",
      "template_version": 1,
      "hosts": [{"hostname": "relay.example.test"}],
      "presets": ["relay"],
      "features": [{
        "id": "wallet",
        "kind": "balance",
        "label": "面板余额",
        "drivers": ["new_api", "sub2api"],
        "recommended": "new_api"
      }]
    }],
    "provider_presets": [{
      "id": "relay",
      "platform": "codex",
      "label": "Relay Demo",
      "provider": "Relay Demo",
      "default_name": "Relay Demo",
      "base_url": "https://relay.example.test/v1",
      "interface_format": "openai",
      "model_mappings": []
    }]
  }
}
```

将它保存为新目录下的 `plugin.json`。示例域名 `.test` 只用于离线识别，不要填写真实密钥。改造时请同时更改包 ID、名称、域名、预设地址和协议；不要用正式包的 ID 覆盖用户已安装的版本。

## 从安装到逐账号启用

1. 在 AI Switch 桌面版的「插件」中选择本地文件夹，目录根下应直接有 `plugin.json`。核对来源、功能、请求目标及文件内容，再启用默认停用的 V2 包。Web 端不能提交服务器文件夹路径。V2 不从 URL 安装，也不是 OTools 的 `.oplg`。
2. 新建 API Key 账号，输入接口地址，核对供应商。上例匹配 `https://relay.example.test/v1`。只有 HTTPS 标准端口参与第三方自动识别；精确主机优先，其次是显式 `include_subdomains: true` 的最长域名后缀。同级冲突时手选，手动选择「自定义」也会保留。匹配不会替换已输入的代理地址。
3. 在当前账号核对功能并保存。`recommended` 只是建议，不会开启余额查询。内置驱动使用原有账号查询流程；专属功能还要在已保存账号的供应商功能面板复核请求方法、目标、认证和读取字段，单独授权后再查询。执行写操作前先核实影响和潜在费用。
4. 旧账号只改名称不会套用新模板。批量预览只处理选中的账号，勾选确认后只迁移来源和模板版本；变更来源会移除旧绑定的专属查询、授权和快照。功能请在单个账号里调整。取消预览不写回。

## 清单、普通设置与高级配置

包 `id` 长度为 1–64，由小写字母或数字开头，可含 `-`、`_` 和非连续的 `.`。每包声明 1–50 个供应商。包内供应商、功能、模板请求和 `handler` 使用不含点的局部 ID；供应商不能使用内置或官方保留名，功能不能叫 `provider`。宿主把 `main` 注册为 `relay-demo:main`。不要在清单中手写这个完整 ID，也不要把预设的 `provider` 展示名当作 ID。

每项供应商必须有 `id`、`label`、正整数 `template_version`。`hosts` 用裸域名，不写通配符、协议、端口或路径。`presets` 引用同包 `provider_presets[]` 的局部 ID，不能重复引用。`features` 可省略。未知清单字段会导致校验失败。

| 账号中看到的选项 | 作者声明 | 保存与执行方式 |
|---|---|---|
| 供应商、地址与协议 | `hosts`、`presets` | `provider` 保存身份；协议、平台、账号类型独立，不从请求反推 |
| 常用兼容开关 | `kind: pipeline`，`targets` 指定 `lane`、`plugin_id`、可选 `fields` | 与高级请求、响应、恢复链共享同一个实例。调整顺序、参数或旁路不产生第二条执行链 |
| 余额查询 | 每个供应商最多一个 `balance`，`drivers` 可含 `new_api`、`sub2api`、`ai-switch-saas`、`custom`、`self` | 账号独立选一个或关闭；`self` 解析成 `<包>:<供应商>:<功能>`，例如 `deepseek:main:wallet` |
| 模型、用量、操作 | `models`、`usage`、`action` | 独立开关、独立授权；模型先预览，用量不写余额，操作只手动触发 |

`targets` 有 1–32 项，只能引用内置或本包声明的中间件；`lane` 取 `request`、`response`、`recovery`。同一供应商不能把同一个方向的同一个插件分给两个开关。`fields` 仅引用描述符的配置键。只有宿主允许的本地兼容变换能设 `enabled_by_default: true`，见 [relay-demo 完整清单](../../examples/providers/relay-demo/plugin.json)。专属功能、第三方脚本和余额查询不能默认开启。

### V2 中间件的配置与生命周期

- **只在新增时复制。** 账号第一次把 `pack:<包 ID>` 加入某个方向的链时，该实例复制描述符的 `defaults`。重新启用旧实例不会补值；新增另一个方向时才复制当前模板。普通和高级编辑器、校验与执行都以已保存的实例为准。例如新版增加 `rewrite: true`，旧实例没有这个字段，钩子收到的 `ctx.config` 里也没有它。若要兼容旧账号，脚本应显式判断 `ctx.config.rewrite === true`。
- **每次调用独立。** V2 的 `middleware.js` 在每次钩子调用时使用新的 QuickJS 环境，全局变量和闭包不会传给其他账号，也不会传给同一账号的下一阶段。顶层初始化不能通过宿主获取远程图片或写诊断日志。需要跨调用保存数据时，可在[中间件账号事件](middleware.md#每次尝试结束时的账号事件)中声明 `state.read` / `state.write`，通过 `host.state` 读取或提交当前账号、当前插件的私有状态。这些权限不包含专属功能授权或供应商任务状态，也不能代替用户对账号的单独授权。
- **确认的是本次安装的内容。** 所有 V2 包都要确认本次安装的清单；如声明了 `middleware.js` 或 `provider.js`，也会校验这些脚本。重新加载只执行校验过的内容；修改安装目录的文件不能直接启用新版。遇到内容不一致或旧安装缺少校验记录时，从可信的本地目录重新安装、核对权限并启用。包级确认不能代替账号级的专属请求授权。

## 可运行的专属查询

另建目录，保存下面的 `plugin.json` 和 `provider.js`。假设测试面板返回 `{"balance":0}`，金额为美元、口径是整个账户。这里用固定测试响应验证，不连接示意域名。真实的多币种解析见 [DeepSeek 脚本](../../examples/providers/deepseek/provider.js)。

```json
{
  "schema_version": 2, "id": "sample-wallet", "version": "1.0.0",
  "name": "示例钱包", "description": "读取账户余额", "author": "Example", "license": "MIT",
  "contributes": {
    "provider_script": {"file": "provider.js", "api_version": 1},
    "providers": [{
      "id": "main", "label": "示例钱包", "template_version": 1,
      "hosts": [{"hostname": "api.example.test"}],
      "features": [{
        "id": "wallet", "kind": "balance", "label": "账户可用余额",
        "drivers": ["self"], "handler": "wallet",
        "requests": [{
          "id": "balance", "method": "GET", "origin": "https://api.example.test",
          "path": "/user/balance", "auth": "api_key", "response_fields": ["balance"]
        }]
      }]
    }]
  }
}
```

```js
function providerStep(event, ctx) {
  if (ctx.handler !== "wallet") return { type: "error", code: "unsupported" };
  if (event.type === "start") return { type: "request", template_id: "balance" };
  const amount = event.data && event.data.balance;
  if (event.template_id !== "balance" || !Number.isFinite(amount)) {
    return { type: "error", code: "no_data" };
  }
  return { type: "done", value: { remaining: amount, unit: "USD", account_level: true } };
}
```

### 事件、请求和权限边界

`providerStep(event, ctx)` 是普通同步函数，不用 `export`、Promise 或生成器。每步都有新的 QuickJS 上下文，不能靠全局变量保存上一步的值。没有中间件的 `host`、任意 `fetch`、Node/npm、Tauri 或其他账号数据。脚本和返回 JSON 各不超过 256 KiB，每步计算预算 50 ms，任务预算 15 秒。

- `start` 收到 `event.settings` 和 `ctx.handler`。返回 `request` 时，`template_id` 引用当前功能声明的请求之一（1–8 个）。可选 `params` 是查询字符串键值；例如声明 `"params":{"region":["east","west"]}` 才能返回 `params: {region: "east"}`。每次读取最多三次请求，操作最多一次 POST。不能指定头、认证值、任意请求体或目标账号。
- `setting_choices` 只供专属余额功能声明公开选项，例如 `"setting_choices":{"currency":["CNY","USD"]}`。最多 16 个字段、每项 1–32 个不同的短字符串。不要填密钥或自由文本。两个事件收到相同的已选值；选项**不会自动成为查询参数**。
- 模板的 `origin` 是固定 HTTPS 来源，不含路径、尾斜杠或自定义端口。`path` 以 `/` 开头，不含查询串或跳转片段。`hosts` 负责识别，`origin` 才决定请求发往哪里，两者可能不同。`auth` 为 `none` 或 `api_key`，后者由宿主附加当前账号的 Bearer 凭据。只允许直连公网，不跟随重定向；配置账号代理时专属任务拒绝执行，不会静默绕过代理。
- 读取使用 GET，写操作使用 POST。宿主只接受成功的 JSON 响应，限制 1 MiB。`response` 带 `template_id`、`settings` 和投影后的 `data`。`response_fields` 列 1–48 个标量路径，最多 8 层，例如 `balance_infos[].currency` 和 `balance_infos[].total_balance` 依数组下标合并。不能用通配符或整个对象代替字段声明。
- `done` 必须在已授权请求之后返回。`error` 使用短代码（例如 `no_data`），不要带原始响应、堆栈或私密信息。认证失败、无数据和超时都不等于余额 0。

### `done.value` 结构

| 功能 | 返回值 |
|---|---|
| `balance` | `unit` 必填，有限数字 `remaining` 与 `unlimited: true` 二选一。可附 `used`、`limit`、`plan_name`、`group_name`、`notes`、`expires_at`（RFC 3339）。账户级标 `account_level: true`，不要把账单当作余额 |
| `models` | 1–1000 个对象的数组，`id` 必填且唯一，可附 `owned_by`、`supports_1m` |
| `usage` | `metric` 为 `tokens`、`requests`、`cost`、`billing` 或 `quota`；`scope` 为 `account`、`key`、`workspace` 或 `plan`；另需有限数字 `value`、`unit` 和递增的 RFC 3339 `start`、`end` |
| `action` | 只返回 `status`：`completed`、`already_done` 或 `rejected`。POST 发出后若超时或取消，宿主可记为 `unknown`（结果待确认）。不要自动重试，应先向供应商核实 |

## 为什么识别到了供应商但没有发请求？

识别、安装、打开编辑器和预览都不会调用供应商。先检查包是否启用、是否存在同域冲突，再看当前账号是否选中该驱动并保存。专属功能还需核对账号授权与目标地址，然后手动触发；停用、撤权、改 Key 或切换驱动后旧任务不能继续写入。若示例本来就只提供地址预设，则没有对应的专属查询入口。

## 升级与回退

`version` 记录包版本；调整模板时提升 `template_version`。新版本的代码和默认值是两件事：升级不会批量改写已保存的账号，重新启用新版代码前仍要审阅变更，专属请求按账号重新授权。禁用只暂停包的实现，不删除账号或清除已保存的开关；不会撤销已经发送的 POST。卸载后原 ID 和配置仍保留，依赖该包的功能不可用。恢复时安装同一 ID 的可信版本，再启用、检查权限并按需授权。改包 ID 会注册为另一个供应商，不会接管旧账号。复制和导入不转移专属授权。

## 离线验证

- [relay-demo](../../examples/providers/relay-demo/)：无脚本，复用内置驱动和明文推理兼容开关。
- [deepseek](../../examples/providers/deepseek/)：按币种读取账户总可用余额，区分零、缺少数据和重复币种。
- [aliyun-model-studio](../../examples/providers/aliyun-model-studio/)：北京、新加坡地址和模型预设，不声明账单或余额。
- [xingchi](../../examples/providers/xingchi/)：同包提供可选 Responses 请求兼容、钱包或单 Key 配额、今日消费明细和模型预览。只使用 API Key，不涉及网页登录或签到。

除 relay-demo 外的包内含真实服务域名。只运行下列测试时使用本地目录、临时数据和[固定响应](../../examples/providers/fixtures/)，不需要真实 Key。不要把启用后的手动查询当作离线测试。

```sh
node --test scripts/provider-examples.test.mjs
cargo test --manifest-path src-tauri/Cargo.toml --lib -- provider_example_install_ provider_journey_xingchi
pnpm middleware:docs:test
```
