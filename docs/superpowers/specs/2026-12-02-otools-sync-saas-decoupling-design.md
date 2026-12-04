# otools 功能同步与 SaaS 解耦设计

日期：2026-12-02

## 基线定义

本次同步不再以旧审计中的 OT v0.1.8 或历史提交为基线，而采用两个仓库当前本地状态：

- **功能源基线（OT）**：`D:\Repos\xyito\otools\otools-ai-switch` 的 `main`，当前提交 `d2133d9a308586bc6307f7402f4c35c707009fe6`，对应 `v0.6.3` 之后的最新代码状态（提交标题：`feat: add GPT-6.2 built-in model baselines`）。
- **目标基线（独立版）**：`D:\Repos\xyito\open\ai-switch` 的 `main`，HEAD 提交 `23265d828ce03485e4b5cd5f8ac291d33b025a6c`（tag `v0.22.0`）；合并时以 HEAD 加当前工作区未提交差异作为目标状态，保留并审查这些现有改动。
- **基线使用方式**：OT `main` 是共同功能的行为基线；独立版当前工作区是保留 SaaS 和其他独立版特有能力的合并基线。后续差异判断以这两个快照为准，不回退到历史 tag，也不覆盖独立版已有未提交成果。
- **同步范围**：从 OT 当前基线重新审查共同功能；对独立版特有能力建立保留清单；对 SaaS 建立独立边界；对设置、Gateway、Traffic、replay、模拟器和 OAuth 重新做完整对标。

## 1. 目标

将独立版 AI Switch 与插件版 `otools-ai-switch` 的共同功能重新对齐，以插件版当前实现作为功能基线，补齐以下范围：

1. OAuth 真实登录 adapter，包括官方 CLI / Gemini / Grok 的实际启动、授权、凭据读取与导入流程；终端 OAuth adapter 不纳入同步范围。
2. 内置 JS 中间件的完整协议、宿主能力、脚本资源和执行链，使已复制的内置脚本真正可执行。
3. GatewayScreen、设置页、导航入口及其相关 API/UI。
4. TrafficScreen、Traffic replay、流量模拟器等插件版功能，采用 OT 的完整交互和行为作为基线，而不是在旧独立版页面上继续叠加补丁。
5. 保留独立版特有能力，包括 SaaS、图片生成、MCP、Skills、Vibe/终端工作区、独立账号池和其他不属于 OT 的功能。

核心原则：**OT-first full port + independent-feature reattachment + SaaS boundary isolation**。

## 2. 纠正后的范围判断

上一轮方案中以下判断作废：

- 不再以独立版当前“纯数据启动计划”作为 OAuth 的硬限制；真实 adapter 必须启动官方 CLI 或 OAuth 流程，达到插件版同等功能。
- 不再以独立版当前 `handle(event, config, host)` 且只开放少量能力的宿主协议限制 OT 脚本；需要兼容 OT 的 `policy`、请求/响应/流事件 hook 及其宿主 API。
- 设置页属于同步范围，不能因为独立版存在额外设置就跳过；应以 OT 设置结构为基线，再挂入独立版和 SaaS 扩展。
- 流量页面、模拟器和 replay 不采用保守叠加；OT 的 TrafficScreen、`trafficReplay.ts`、交互状态和测试作为基线直接移植，独立版后端字段差异通过适配器解决。
- GatewayScreen 不再视为“导航风险”而跳过，应完整接入。

“保留安全”不再等同于保留独立版当前的功能限制。实现以 OT 的真实行为为准，同时保留不影响功能一致性的基础安全措施，例如凭据不进入日志、外部路径校验、进程超时、脚本大小和执行时间上限、OAuth 回调与授权地址校验等。

## 3. 方案比较与选定方案

### 方案 A：直接以 OT 为基线整体移植

覆盖 OT 的 OAuth、内置脚本宿主、Gateway、Settings、Traffic 和相关组件，再把独立版特有功能重新合并。

优点：功能差异最小，能避免在旧独立版实现上持续打补丁；模拟器、replay、设置页等复杂功能可以直接复用已验证实现。

缺点：OT 文件可能覆盖独立版已有的 SaaS、图片生成、MCP、Skills、Vibe、账号池等能力；如果没有边界清单，容易出现“同步了 OT 但删掉独立能力”。

### 方案 B：保留独立版核心并逐点兼容 OT

保留当前独立版页面、协议和安全模型，只补少量兼容层。

缺点：已经证明会留下真实 OAuth、脚本协议、设置、Gateway 和 replay 的结构性缺口，也会使两个版本继续维护两套语义。

### 方案 C：先重构成全新统一协议再移植

先统一 OAuth、插件和流量事件 schema，再重写页面。

缺点：范围最大，无法快速获得可用结果，且会把本次同步扩大成完整架构重写。

### 选定：方案 A 的修正版

采用 OT-first 整体移植，但不直接覆盖独立版特有能力。移植前先建立保留清单和 SaaS 边界；移植后把独立版特有能力作为扩展重新注册。对于 TrafficScreen 和模拟器，允许直接覆盖 OT 对应实现，再通过 API adapter 接回独立版后端。

## 4. SaaS 解耦设计

### 4.1 边界

SaaS 不是 OT 同步功能的一部分，而是独立版的可选业务模块。SaaS 相关页面、管理 API、计费、用户/密钥、配额、在线服务状态和 SaaS 专用设置必须保持在 SaaS 模块内。

现有目录 `src/saas` 与 `src-tauri/src/saas` 作为主要边界，后续整理目标是：

- 核心前端页面只依赖通用的 `SaasFeature`/能力查询接口，不直接拼接 SaaS API 请求。
- `App.tsx` 和 `AppLayout.tsx` 只负责注册可选 SaaS 页面和导航，不把 SaaS 业务逻辑散落到通用屏幕。
- `SettingsScreen` 以 OT 设置为主体，通过 SaaS 设置扩展槽挂载 SaaS 面板；SaaS 未启用时不显示 SaaS 控件。
- 核心 Rust 服务、路由和模型不直接依赖 SaaS 计费实现；SaaS 专用命令仍由 `src-tauri/src/saas` 提供，并通过明确的边界调用核心能力。
- 通用类型不携带 SaaS 专用字段；需要跨边界的数据使用独立的 SaaS DTO/adapter。
- SaaS 开关、权限和登录状态由 SaaS 模块统一提供，核心页面不得各自读取或缓存一套 SaaS 状态。

### 4.2 保留的独立版能力

同步 OT 时不得删除以下独立版能力：

- SaaS 管理、计费、用户/密钥和 SaaS 专用页面；
- 图片生成及其任务/资产页面；
- MCP、Skills、Vibe/终端工作区；
- 独立版账号池、路由凭据、备份/导入导出和独立版已有的客户端接入能力；
- 独立版已有的隐私审计、平台能力和其他 OT 没有的功能。

终端 OAuth adapter 属于本次明确不保留的 OT 功能；这不自动删除独立版 Vibe/终端工作区，二者分开处理。

## 5. 四个同步工作流

### 5.1 OAuth 真实 adapter

以 OT 的真实实现为基线，移植：

- Claude 官方 CLI 启动、隔离配置目录、setup-token 捕获和清理；
- Gemini OAuth 的授权 URL、PKCE、loopback callback、token exchange/refresh 和凭据标准化；
- Grok OAuth/CLI 的授权、token refresh、凭据配置和错误脱敏；
- 本机 CLI 凭据检测、显式导入、授权地址校验、取消/重试/过期状态机。

接入目标版已有的 session 生命周期、账号池和导入事务；不能另起一套账号存储。

### 5.2 内置 JS 中间件

以 OT 的脚本协议为准，完整移植：

- `manifest.json`、`sdk.js`、failure rules 和所有内置脚本；
- `policy(config, ctx)`；
- `onRequest(body, ctx)`、`onResponse(body, ctx)`、`onStreamEvent(event, ctx)` 等 hook；
- raw bytes、headers、Brotli、图片 data URL、规则匹配和日志等宿主能力；
- OT 的插件 descriptor、stage、capability、policy 和 legacy rule 兼容字段。

目标版现有 `handle` 协议保留为兼容入口，但不能继续作为唯一执行协议。脚本宿主执行结果最终转换为目标版已有的 `HookOutcome`/pipeline outcome，避免重写整个 route proxy 链。

### 5.3 Gateway 与 Settings

- GatewayScreen 以 OT 页面为基线整体移植，接回目标版已有的 route proxy 状态、API key、模型测试、模型列表和实时日志命令。
- App/AppLayout 导航、深链、权限和页面容器一并同步。
- SettingsScreen 以 OT 设置布局和字段为基线同步，不再只补单个入口；然后通过扩展槽重新挂入图片生成、SaaS、MCP、Skills、独立版隐私和其他目标版专属设置。
- SaaS 设置只通过 SaaS 扩展注册，不把 SaaS 判断散落到每个 OT 设置组件中。

### 5.4 Traffic、replay 与模拟器

- `TrafficScreen.tsx`、`trafficReplay.ts` 及相关测试直接采用 OT 版本作为 UI/交互基线。
- 保留并整合 live、replay、simulation 三种模式，以及回放时间范围、分页加载、速度、播放/暂停、选择过滤、历史账户和金额展示。
- 如果目标版后端事件字段比 OT 少，不复制两套页面；新增 `trafficReplayAdapter`，将目标版事件转换为 OT 页面所需的最小模型。
- 不伪造目标版不存在的计费字段；没有真实金额时显示未知/未记录状态。
- route-proxy 实时活动和独立版模拟数据接入 OT 页面已有的 model/viewport 结构。
- SaaS 流量或计费展示若确有独立需求，通过 SaaS 扩展区域或 adapter 加入，不改变核心 TrafficScreen 的 OT 语义。

## 6. 实施顺序

1. 建立 OT 与独立版功能/文件/命令清单，明确保留、覆盖、适配三类结果；冻结 SaaS 边界清单。
2. 先完成 SaaS 解耦所需的注册接口和扩展槽，保证后续整体移植不会丢独立能力。
3. 移植并测试内置脚本协议和宿主，先让真实内置脚本在独立版执行链运行。
4. 移植 OAuth adapter，接入现有 session、凭据导入事务和前端状态机。
5. 移植 GatewayScreen 与导航。
6. 直接移植 SettingsScreen，重新挂接独立版与 SaaS 设置扩展。
7. 直接移植 TrafficScreen/replay/simulation，并实现后端事件 adapter。
8. 做全量对标审计：OT 功能不得回退，独立版特有功能不得消失，SaaS 未启用时核心流程仍可运行。

每个工作流都先写失败测试，再实现；不在未验证的情况下直接覆盖大文件。

## 7. 验收标准

### 功能

- Claude、Gemini、Grok 可以完成真实授权/登录、取消、重试、过期和导入；终端 OAuth adapter 不要求实现。
- 24 个以上内置脚本可在目标版真实请求/响应/恢复链执行，不能只是嵌入资源可读取。
- GatewayScreen 可从导航进入，状态、key、模型测试、模型列表和实时日志均可用。
- 设置页包含 OT 对标功能，并显示独立版和 SaaS 专属扩展。
- Traffic 页面支持 live、replay、simulation，分页/速度/播放控制和筛选行为与 OT 对齐。
- SaaS 功能保持可用，且不会把 SaaS 业务逻辑散落到 OT 核心页面。

### 工程

- `pnpm typecheck`、`pnpm test:run`、`pnpm build`、`pnpm rust:check`、`pnpm rust:test` 全部通过。
- 新增 OAuth、脚本宿主、Traffic adapter、SaaS 注册边界测试。
- `git diff --check` 通过。
- 不创建额外 Cargo 构建通道，不修改或删除用户当前未提交的既有改动。

## 8. 待实现者做出的局部决定

以下事项不再作为产品方向问题，实施时按代码现状决定并记录：

- 目标版现有命令与 OT 命令名称不同的地方，优先保留目标版公共 API，新增 adapter；
- OT 组件与目标版同名但职责不同的地方，优先拆出明确命名的独立组件，避免静默覆盖；
- SaaS 扩展槽的具体接口，以设置和导航两个真实调用点为准，避免提前建设通用插件系统；
- 只有 OT 才有且独立版不需要的终端 OAuth 代码不移植。


