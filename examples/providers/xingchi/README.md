# 星驰 API · AI Switch V2

这是按 AI Switch 公开接口实现的非官方 API Key 适配包，不是 Magpie 原包，也不需要 Node 或 npm。核对日期：2026-12-15。参考 [Magpie 星驰插件 0.5.4 的协议说明](https://github.com/2228293026/magpie-plugin-xingchi/blob/e303e4f0b2b0178dfdd351c596cea49f6a450ee1/README.md)与[实现](https://github.com/2228293026/magpie-plugin-xingchi/blob/e303e4f0b2b0178dfdd351c596cea49f6a450ee1/index.mjs)。只做过离线验证，未用真实账号联调。

## 安装和使用

1. 在支持 Provider V2 的 AI Switch 内打开「插件 → 安装与管理 → 从文件夹安装」，选择同时包含 `plugin.json`、`middleware.js`、`provider.js` 的 **xingchi** 目录。压缩包需要先解压。检查源码和权限后手动启用。不要把它当作 OTools 的 `.oplg` 安装。
2. 在 Codex 下新增 API 账号，选择「星驰 API · Responses（插件）」预设，使用本人有权使用且已绑定分组的星驰 API Key。预设填入 `https://api.xingchiapi.com/v1` 和 `openai-responses`。手填地址时也要核对接口格式，地址末尾不要再加 `/responses`。此包只识别 API 域名，不匹配面板或其他子域。
3. **仅当客户端每轮都发送完整历史时**，勾选「星驰 Responses 兼容」。已有账号可在「请求处理」中切换，普通和高级模式编辑同一个实例。这个开关默认关闭，不会修改其他账号。
4. 需要读数时，在「高级 → 中转站余额查询」选择「星驰余额与用量」并保存。重新编辑，在「基础 → 供应商功能」核对目的地和字段，再选择「授权此账号 → 查询余额」。鼠标悬停在账号列表的余额上查看返回的消费明细。
5. 需要模型时，在「基础 → 供应商功能」启用「星驰模型列表」并保存。重新打开，独立授权后点「获取模型」。勾选模型、点击「采用所选模型」后还需保存账号。预览本身不改模型映射，也不会发起生成测试。

## 发送哪些请求

| 功能 | 目标 | 处理方式 |
| --- | --- | --- |
| 兼容处理 | 不产生额外请求 | 仅在正常请求的协议转换后处理星驰 `/v1` 预设的 Responses 正文。只声明 `request.transform`，不设置认证头、不改客户端标识、不追加重试。 |
| 余额与用量 | `GET https://api.xingchiapi.com/v1/usage` | 优先区分有限额 Key 和共享钱包。旧版 `quota.remaining` 显示为 Key 配额；有明确限额时只显示接口报告的上限与已用值。钱包不把余额与消费相加来推算上限。缺少有效金额或币种不写成 0 或不限。 |
| 模型列表 | `GET https://api.xingchiapi.com/v1/models` | 仅申请 `data[].id`，按返回顺序去重并排除 `gpt-image` 系列。空列表、无有效 ID 或请求失败不添加猜测的模型。 |

两个 GET 使用当前账号的 API Key，由宿主附加认证；按账号、按功能分别授权。**目标固定，不跟随手动修改的代理地址。** 使用其他服务或反代提供的 Key 时，不要授权发送给星驰。专属任务不支持通过账号或应用代理请求，不能直连时请保持关闭。禁用包会暂停功能，但不会删除账号或撤回已发请求；如需撤权，请在停用前点「撤销授权」。

今日消费优先读取 `usage.today.actual_cost`，缺失时才读取 `cost`；请求数和 tokens 也只读 `today`。`usage.total` 单列为累计消费。未提供明确起止时间，故显示为余额明细而非独立时间段账单，不从累计值推断当天用量。不同币种不合并。此处不代表面板的分组专属额度。

## 兼容范围

- 使用宿主已有的协议桥接。兼容开关会移除 `previous_response_id`、设置 `store: false`，将纯文本 system/developer 消息追加到已有 `instructions`；只有指令没有用户输入时，把指令作为一条用户消息。工具调用、工具结果和混合媒体内容不做文本化归档。只凭响应 ID 续聊的客户端不能靠本插件恢复历史。
- GPT 请求已有 `reasoning` 时将 `ultra` 转为 `max`；新实例默认勾选「自动请求推理摘要」，只在没有指定 `summary` 时补 `auto`。可在「请求处理」中取消，不会替换显式摘要选项。宿主的连通性探测会跳过该处理阶段，不能替代正常请求的验证。
- 不接管浏览器、不读取网页令牌，不提供面板登录、自动签到、抽奖、分组改绑、倍率查询、历史打包或自动续接。没有修改或绕过服务端的客户端准入要求。若服务端拒绝当前客户端或分组，请核实服务授权；不要把网页登录凭据填进 API Key 栏。

## 离线验证

在 AI Switch 源码仓库根目录运行。测试用临时 SQLite、虚拟 Key 和固定响应，不请求星驰：

```sh
node --test scripts/provider-examples.test.mjs
cargo test --manifest-path src-tauri/Cargo.toml --lib provider_journey_xingchi
pnpm exec vitest run tests/AccountsScreen.test.tsx -t "Xingchi preset"
```
