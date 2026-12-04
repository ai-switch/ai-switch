# 内置脚本协议与真实执行链验收

日期：2026-12-04
计划：`docs/superpowers/plans/2026-12-03-builtin-script-protocol.md`
设计：`docs/superpowers/specs/2026-12-02-otools-sync-saas-decoupling-design.md`

## 范围与基线

- OT 冻结基线仍为 `d2133d9a308586bc6307f7402f4c35c707009fe6`，不改写为另一份已完成增量计划的基线。
- 本轮续接 Task 5；Task 1–4 与 Gemini / DeepSeek Harness / 请求日志的既有增量不重做。
- 独立版在 `main` 直接工作，保留原有未提交修改；没有提交、推送、发版或开始 OAuth / Gateway / Settings / Traffic 子计划。
- 当前状态：Task 5 的实现与全部验证已完成；整批 fresh-context 审查仍在进行，尚不宣称整批最终验收完成。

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

以上均为本轮最终源码的实际结果，不以旧 Task 4 数字替代。既有 Rust warnings、OCR Vite externalization / eval 提示未顺带清理；fresh-context 审查结论在完成后追加。

证据目录：`.superpowers/sdd/2026-12-03-builtin-script-protocol/`，日志前缀 `task-5-`。未提交前保留本计划快照及日志，未清理其他计划的证据目录。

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
