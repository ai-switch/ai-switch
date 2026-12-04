# 内置脚本协议与真实执行链验收

日期：2026-12-04
计划：`docs/superpowers/plans/2026-12-03-builtin-script-protocol.md`
设计：`docs/superpowers/specs/2026-12-02-otools-sync-saas-decoupling-design.md`

## 范围与基线

- OT 冻结基线仍为 `d2133d9a308586bc6307f7402f4c35c707009fe6`，不改写为另一份已完成增量计划的基线。
- 本轮续接 Task 5；Task 1–4 与 Gemini / DeepSeek Harness / 请求日志的既有增量不重做。
- 独立版在 `main` 直接工作。Task 5 完成时保留原有未提交修改；随后按用户要求，以 `a6b412b99ff5077669ce188e81f394c0f48ec300` 完成本批本地提交。未推送、发版或开始 OAuth / Gateway / Settings / Traffic 子计划。
- 当前状态：Task 1–5 实现、最终独立审查与修复验证已收口。审查发现的 1 项 Important（HTTP 400 永久认证失效可被脚本 return 绕过撤销）已通过真实代理回归 RED→GREEN 修复；无剩余确证 Critical / Important / Minor。审查覆盖限制见下文，不代表整个 OT 同步项目已完成。

## 真实脚本覆盖

- manifest 的 **13 个条目、19 个声明 hook** 均有 fixture，加载真正的嵌入源码，并断言业务输出而非只检查字符串存在。
- **26 个源码绑定**全部经过 QuickJS 解析、加载及声明 hook 可调用检查；对应 23 份独立 middleware JS，加上 SDK 共 24 份 JS 文件。三个 response 别名复用 canonical request 源码，不把重复绑定算成额外脚本。
- 请求行为包括 Brotli 字节与 header / 解压 round-trip、自定义请求头、图片裁剪、远程图片受限 host 替换、内容拒绝恢复、强制 reasoning、轮次提醒、自定义工具转换、明文推理归一化、跨资源字段剥离、加密内容清理。
- recovery 覆盖 retry policy / 规则动作、stream policy / continuation 命令、account-health policy / 失败记录命令。SSE 原生脚本验证切片重组、控制帧和已有 `value` 字段不被错解包。
- 真实 route-proxy 验证 canonical 请求清理确实到达上游、旧 response ID 确实改写上游响应，以及旧 `handle` 脚本在真实请求和响应阶段仍可执行；复用 Task 4 的真实重试、健康状态、恢复、隐私与流测试。
- 另外执行八个旧 schedule 源码的真实 policy fixture；旧 imageLimit / inlineRemoteImages 绑定保持可用。

测试主体：
- `src-tauri/src/services/builtin_plugins/real_script_tests.rs`
- `src-tauri/src/services/plugin_js_host.rs`（受限图片 host 的既有私有 seam）
- `src-tauri/src/services/route_proxy_service/plugin_pipeline_tests.rs`

## Task 5 新复现并修复的问题

### 1. 旧 response 别名静默不执行

真实代理 RED 复现三个 `builtin.response.*` ID 虽能定位源码，却仍携带 request stage / hook / capability，因此从未改写响应。修复仅调整这三个别名的运行时 descriptor 为 `response` / `onResponse` / `response.transform`；canonical manifest 请求 ID 不变。

### 2. 正常远程图片请求触发 QuickJS 栈溢出

真实嵌入脚本在普通 `messages → content → image_url` 输入上触发 `RangeError: Maximum call stack size exceeded`；临时测试内的异常追踪定位到递归 `collect`。仅将合并图片脚本与旧 inline 脚本的 collect / replace 改为迭代 worklist，不提高 256 KiB 栈，不放宽中断、内存、URL 或 host 调用限制。

### 3. 旧图片 ID 缺失 catalog metadata

RED 复现旧 `builtin.request.imageLimit` 被当作未知内置插件；新增不出现在正常 catalog 列表中的兼容 descriptor，使用原嵌入源码与原 stage / hook。裁剪插件不获 `network.image` 权限；旧固定十张语义保留，UI 已有 catalog migration 不改写。

## 兼容与安全回归

- 缺失 / 非法 policy、请求和响应 hook 抛错 / 无限循环 / 无法序列化 / 非法 wire tag 均不改写原始 body。
- 请求 wire effects 不泄露到 response / stream / lifecycle hook。
- 真实远程图片脚本只在受限 capability 存在时调用受控 fetch seam，失败 URL 保留；实际 HTTP 的 DNS/IP、SSRF、重定向、超时和体积限制由既有 host 测试继续覆盖。
- 非 JS Rust host 的合法 effects 仍可返回，凭据读取 effects 仍被拒绝。
- `PrivacyMaskSettings` 保留脱敏审计和错误提示；SaaS API 不可用时审计及生图设置仍可使用，未把 SaaS 逻辑混入脚本宿主。
- manifest、SDK、错误规则及其他 21 份 middleware JS 与冻结 OT 内容一致；仅上述两份图片源码有已说明的有界栈适配。

## 已完成验证

| 命令 / 范围 | 实际结果 |
| --- | --- |
| `pnpm typecheck` | 通过 |
| 相关 Vitest | 7 文件 / 70 tests passed |
| `pnpm test:run` | 130 文件 / 1359 tests passed |
| `pnpm build` | 通过 |
| `cargo test real_scripts --lib` | 6 passed |
| `cargo test builtin_plugins --lib` | 11 passed |
| `cargo test plugin_pipeline --lib` | 35 passed |
| `pnpm rust:check`（既定 AI 通道） | 通过 |
| `pnpm rust:test`（同一 AI 通道） | 2573 passed / 13 ignored / 0 failed；main / doc-tests 通过 |
| `pnpm server:check`（同一 AI 通道） | 通过 |
| 定向 `rustfmt --check` | 通过 |
| `git diff --check` | 通过（既有 CRLF 提示保留） |

以上为 Task 5 提交前最终源码的实际验证结果，不以旧 Task 4 数字替代；最终独立审查后的 I-1 修复另有本轮新验证，见下文。既有 Rust warnings、OCR Vite externalization / eval 提示未顺带清理。

证据目录：`.superpowers/sdd/2026-12-03-builtin-script-protocol/`，日志前缀 `task-5-`。本次修复及验收文档随用户要求的后续本地修复提交归档；继续保留本计划快照及日志，未清理其他计划的证据目录或原有 `.zcode/`。

## 实施裁决与兼容代价（按发生顺序）

1. raw bytes / header tags 仅允许 request / response body hook 返回；policy / stream 保持各自返回契约。代价：放错阶段的 wire effect 会被拒绝，而非跨阶段生效。
2. 特权 host API 同时绑定内置 ID、精确嵌入源码和 manifest 能力。代价：修改过的自定义源码不会继承内置权限，需要独立授权机制。
3. 复用 OT SDK，并把 OT 规则模型隔离在 `failure_rules::ot`，不替换独立版旧规则。代价：未来调整规则时需维护适配边界。
4. 仅受限图片 I/O 等待不消耗 JS 50ms 预算，保留中断与每 hook 16 次原生调用。代价：超过调用配额的脚本会被拒绝。
5. route-proxy 集成测试放入单独 include 文件，不重排主代理文件。代价：测试维护多一个文件，无运行时影响。
6. 无显式 v2 pipeline 的账号保留旧 Rust transforms；v2 由阶段化脚本接管，passthrough 不偷偷执行旧功能。代价：错误 v2 配置 fail-open，不代为启用旧 effects；认证和传输管理头不受任意 patch 控制。
7. 隐私记录逐请求传至真实 response / stream 后还原，不在构建请求时假跑响应。代价：二进制 / 非 JSON body 保持原样，不承诺结构化遮罩。
8. health action 使用共享原账号 / 模型事务的窄 policy override，DB 加锁前解析动作。代价：后续维护须保留该入口与认证 / 硬额度结算的优先关系，不另建存储。
9. 三个旧 response ID 使用响应阶段元数据，canonical 请求 ID 不变。代价：曾依赖其静默 no-op 的旧配置现在会执行原本明确选择的清理。
10. manifest fixture 表放入 cfg(test) 模块，图片 fixture 复用私有 JS seam。代价：维护多一个测试文件，不扩大生产 host API。
11. 两个图片源码只把递归遍历改为迭代，不提高栈 / 中断 / 内存预算。代价：恶意或过大输入仍会在同样的预算下 fail-open。
12. 两个旧图片 ID 作为非列表别名保留原源码、阶段和能力。代价：旧 imageLimit 维持固定十张，直到既有 UI catalog migration；不额外授予网络权限。

## 最终独立审查与 I-1 修复

原始独立审查已归档到 `docs/validation/2026-12-04-builtin-script-final-review.md`，针对产品提交 `a6b412b`。原报告的“不通过”结论作为修复前证据保留，不回写为独立复审通过。

### I-1：脚本停止重试不得绕过永久认证失效结算

- 复现：显式 v2 pipeline 的 `builtin.recovery.retry` 使用 `rules: []`，上游返回 HTTP 400 `invalid_grant` / 已撤销 refresh token；旧终局判定只识别 401/403 等类别，脚本 `return` 在数据库撤销前提前返回。
- 实际 RED：`ot_pipeline_retry_stop_cannot_bypass_permanent_auth_revocation` 启动本地 HTTP fixture、经过真实代理并查询数据库，得到 `ok` 而不是 `revoked`；不是编译或测试环境错误。
- 最小修复：`plugin_failure_event` 复用现有 `classify_proxy_failure` 的 `Permanent` 判定；不另列一份失效字符串、不改账号存储、不重排主代理、不放宽脚本/网络预算。
- 修复后验证：**已完成**；聚焦 `plugin_pipeline` **36 passed / 0 failed**，前端全量 **130 文件 / 1359 passed**，Rust 全量 **2574 passed / 13 ignored / 0 failed**，main / doc-tests 通过。

| 修复后命令 / 范围 | 本次新结果 |
| --- | --- |
| `cargo test ot_pipeline_retry_stop_cannot_bypass_permanent_auth_revocation --lib`（修复前） | RED：数据库 `ok` ≠ `revoked`，0 passed / 1 failed，退出 101 |
| `cargo test plugin_pipeline --lib`（修复后） | GREEN：36 passed / 0 failed，含新 400 与原 401 回归 |
| `pnpm typecheck` | 通过，退出 0 |
| `pnpm test:run` | 130 文件 / 1359 passed，退出 0 |
| `pnpm build` | 通过，退出 0 |
| `pnpm rust:check` | 通过，退出 0 |
| `pnpm rust:test` | 2574 passed / 13 ignored / 0 failed，main / doc-tests 通过，退出 0 |
| `pnpm server:check` | 通过，退出 0 |
| 定向 `rustfmt --check` | helper 及新增测试片段通过；不格式化主代理或既有测试内容 |
| CRLF-aware `git diff --check` | 通过，保留仓库既有 Markdown 行尾；新增审查文档另检尾随空白 |

本次 Rust 命令仍使用 `CARGO_TARGET_DIR=target-codex` 选择既定 AI 通道。原 13 项忽略测试依赖真实服务、凭据/额度、隔离数据库或外部 fixture，未擅自启用。修复后未再次派审查代理：原始发现保留，I-1 由失败用例、最小补丁和新全量 GREEN 证明处理完成，而非声称独立复审通过。

证据日志位于本计划 workspace，前缀 `final-review-`；最终前端会话与 Rust 会话均已读取退出码 0。相对原验证哈希，产品范围只变更 `plugin_pipeline.rs` 与 `plugin_pipeline_tests.rs`；主代理、脚本资源、宿主及 SaaS 边界未修改。

### 审查未判断项与实施裁决

1. 审查只覆盖脚本计划及必要代理调用点，不覆盖整仓与主代理未变更区域。裁决：保留有界结论；代价是不能宣称所有组合都被独立逐行审查。
2. 审查人没有复跑测试。裁决：实现者已核对原日志与 42 个源码哈希，I-1 修复另行运行聚焦和全量验证；代价是不存在“审查人独立重跑”的证明。
3. 未独立重验所有 fixture 的 OT 等价性和全部 legacy/Rust/SaaS 组合。裁决：以已有真实脚本及兼容回归提供动态证据，不把测试存在当等价性证明；代价是组合覆盖非穷举。
4. 未实测真实公网 DNS/特殊路由/NAT64、不同上游、长时间 SSE、跨事件隐私、并发及 native 资源峰值。裁决：保留既有防护，不主动调用外部有成本服务或扩大本次审查；代价是这些场景不获得动态安全或进程级资源保证，64 MiB 仅指 QuickJS heap。
5. 未复现所有 auth/quota/HTTP/语义体/bridge/stream 组合。裁决：将 I-1 作为 Important 修复，同时保留既有终局结算回归；代价是不宣称所有终局路径都已动态穷举。
6. OAuth / Gateway / Settings / Traffic 仍是其他子计划。裁决：本轮只收口当前脚本审查；代价是整个 OT 同步项目仍未全部完成。

### 本轮其他裁决与代价

- 原审查代理网络失败且无报告，改用一个干净上下文的有界替代审查并分段落盘；代价是无法恢复原来未保存的审查劳动，需重读必要范围。
- 永久认证失败沿用既有权威分类，优先于脚本 return；代价是旧配置不能再依靠提前返回保留已被判定失效的账号。
- 原报告与验证证据继续保留，不清理兄弟计划 workspace 或 `.zcode/`；代价是本地证据仍占空间，待修复收口和归档完成后再处理。
- 延后 Minor：无。原始审查只有 1 项 Important，没有确证 Critical / Minor。
