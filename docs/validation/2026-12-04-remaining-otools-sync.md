# 剩余 OT 同步子计划验收

日期：2026-12-04。状态：下述已实现范围的自动化验收已完成；但完整 OT 功能对齐尚未完成，PII 原生推理与 live 真实费用事件/动画仍需补齐，见 `../superpowers/plans/2026-12-04-pii-live-charge-completion.md`。未提交/推送/发布。

## 范围与保护

- 续接会话 98，仅完成 OAuth 真实 adapters、Gateway/Settings、Traffic/replay/simulation 及跨计划验收；SaaS 解耦、内置脚本协议和 v0.23.0 发布不重复实施。
- OT 只读行为基线 `d2133d9a308586bc6307f7402f4c35c707009fe6`；前批冻结增量终点 `c97a843281250bd7edab947af1bf13d0fc2c9b3e`。本次涉及的源功能在该增量内未变化，不扩展到此后的源提交。
- 目标直接在 `main` / `95e43289092fe4d5361a286dcce2128ee4a13279`（Release v0.23.0）上续接。未切分支/worktree，未提交、推送、改版本或 tag；原有 `.zcode/` 不触碰、不暂存。
- 所有 Cargo 验证均用 `CARGO_TARGET_DIR=target-codex`，由本机分流器选择既定 AI 通道；未创建第三套构建目录。不整仓格式化，不格式化主代理巨文件。

## 实现对照

### OAuth

- Codex/Claude/Gemini/Grok 共用真实异步 runtime、互斥 session、取消/超时/shutdown 与进程/监听器清理。原 Codex 显式批量入库接口仍兼容；subscription OAuth 成功仅暂存，必须由用户加入当前账号草稿并保存。
- Claude 使用隔离配置目录和目标已有 portable-pty 运行官方 `setup-token`；Grok 使用官方原生 CLI、隔离 `GROK_HOME/GROK_AUTH_PATH` 与官方 native store 解析；Gemini 使用固定 Google 端点、随机 state、PKCE、loopback Host/path 校验及有界请求/响应。
- Gemini/Grok 刷新按凭据 vendor 而非统一池名称分派，保留 refresh rotation；生产 token endpoint 不由导入数据覆盖。仅 HTTP400/401 的精确 `invalid_grant` 保留失效类别，其余错误不误标撤销，不回显 body/description。
- 本机登录读取有界、只读、不自动入库；已有 Copilot 导入和 direct-mode 登录保护保持不变。未移入 OT Terminal OAuth adapter，独立终端/Vibe 不删除。

### Gateway / Settings

- Gateway 注册独立导航和路由，接真实状态/start-stop/端点/脱敏 Key 显示与显式复制、模型测试/列表、实时日志及详情。
- 实时日志每挂载只有一个 host viewer，先订阅事件后读 snapshot，按 id 去重、限制内存条数；刷新、卸载和晚到 setup 均释放，避免每次轮询增加 viewer。
- 设置以 OT 九个标签页为骨架，保留并重挂独立版 autostart/close-to-tray/CCSwitch、Web/Tailscale/HTTPS、通知、usage存储、请求体上限、模型管理/隐私审计、插件包、生图与 SaaS 扩展。
- 通用设置和 Layout 不依赖 SaaS 业务 API。SaaS disabled/查询错误不阻塞通用设置；MCP/Skills/Vibe/终端的既有入口仍由原 feature composition 管理，不伪造原本不存在的设置项。
- 新全局规则与长会话字段有旧配置默认值、验证和持久化，前者接真实请求脱敏/还原记录，后者接 Claude env 与 Codex catalog；保存失败保留 draft，不误报成功。
- Codex 默认模型枚举、write 和 stale 在 desktop/Web 接同一核心，参数不再被忽略；catalog preview 与实际写入共用生成器，修改长会话阈值也会提示重新写入。

### Traffic / Replay / Simulation

- 页面具备 live/replay、范围校验、分页进度/取消、play/pause/stop、seek 与 0.5/1/2/4 倍速；模拟器只在 live，切换/卸载/hidden 清理旧播放或加载 generation、计时器及声音。
- usage DTO 通过窄 adapter 适配；原 `occurred_at/id` cursor 保留，不将 usage 伪装成逐请求代理日志。缺失平台/客户端/成功状态/耗时显示未记录，不拿当前 catalog 或余额补历史。
- 金额只有实际 upstream price source、明确 USD/CNY 币种与安全正整数时展示。后端 USD 来自现有 `price_usd_micros` 字段，不是对未知币种的猜测。虚拟流水不写真实账单。
- 保留独立 live activity、账户余额 badge、声音 controls、模拟参与者排序与动态速率；后台不累计补扣模拟时间。

## 最终作者复核

本批未委派 reviewer；这是作者复核，不宣称独立或 fresh-context 审查。技能引用的独立 reviewer 文件在本机不可用，按三个计划的 Review Focus 逐项核对变更与调用链。

- Gateway 详情缺少初始焦点、焦点约束和 Escape：先复现失败，再在页面局部补齐，未改变全局动画组件。最新聚焦 30/30。
- Grok 原已有命令/store/refresh 测试，本轮补真实离线 pipe child 成功读取与运行中取消/回收测试，2/2；测试不访问官方站点或真实账号。
- 全局 JSON 脱敏误挡 multipart/空 body：先由真实STT构建回归复现，再只对非空 JSON 应用规则；声明 JSON 但内容错误仍返回失败，音频字节不被当成文本扫描。privacy 聚焦 3/3、最终 Rust 全量 2613 passed，均已确认。
- 回放 `julianday` 把亚毫秒边界舍入：真实 SQLite 回归先失败，改成 UTC 整秒与独立小数排序键，游标使用同一键；新增临近下一秒的纳秒边界、offset 和全分页断言。聚焦 7/7、最终工作区 Rust 全量 2613 passed，均已确认。

## 前序范围的验证（非本批补齐后的最终结果）

| 检查 | 当前已确认结果 |
| --- | --- |
| OAuth 聚焦 | 71 passed / 2 ignored；本机准备/导入 7 passed；新增 Grok child fixture 2 passed |
| 配置服务 | 74 passed，包含显式默认模型和 catalog stale |
| Gateway / viewer / 导航 | 修复后 30 passed |
| 前端全量（最终） | 135 文件 / 1426 passed，含 Gateway 最终键盘修复 |
| 设置/插件/SaaS 边界聚焦 | 5 文件 / 53 passed |
| Rust 全量（最终） | 2613 passed / 15 ignored / 0 failed；main/doc-tests 通过 |
| 最终原生边界聚焦 | 回放 7 passed；provider/global privacy 3 passed |
| typecheck / build / manifest | 最终 typecheck、最终 build 通过；manifest 64/64（发布配置未修改） |
| rust:check / server:check | 修复后最终两项均 exit 0（既定 AI 通道） |
| 修复后最终全量 | 前端 1426 / Rust 2613，均通过 |
| 格式与差异检查 | 定向 rustfmt（排除主代理巨文件）与 git diff --check 通过；新增源文件空白检查通过 |
| 前序工作区保护 | 前序验证时70文件与当时快照一致；本批补齐后的文件已变化，不能据旧快照断言本批无漂移，.zcode始终未触碰 |

Rust 的 15 项 ignored 中有 2 项是由父测试显式启动的离线 CLI fixture 子进程；其余 13 项是既有真 CLI/外部服务/隔离数据库/上游配额等显式人工测试。没有把未实现的产品行为改成 ignored 来凑通过数。

最终自动化命令与原始日志保存在 `.superpowers/sdd/2026-12-03-traffic-replay-simulation/`；源码快照 `verification-source-snapshot.json` 记录本批 70 个产品/测试改动文件的哈希，便于续接核对而非重复执行。各子计划目录保留原始 RED/GREEN 及 `author-review.md`。

## 裁定、能力边界与未实测项目

1. 直接 main、无委派、无自动提交/推送/版本变更，保留工作区及 RED/GREEN 证据。代价：只有作者复核，不等同外部独立审查。
2. Claude 所需 PTY 用目标已有 portable-pty，未复制被明确排除的 Terminal OAuth adapter。代价：需要持续维护 CLI 平台进程回收兼容性，已增加离线进程测试。
3. 沿用独立版现有进程环境代理，不复制 OT 的另一套 configured_proxy 状态。代价：授权 CLI 仍受现有环境代理语义影响。
4. PII 原生模型推理不是当前目标 runtime 已实现的能力，不展示没有实现的推理开关；保留真实模型下载/状态管理，全局规则使用现有规则脱敏器。代价：**未声明具备 OT 的原生 PII 模型推理能力**，这一边界不能被“全部移植”措辞掩盖。
5. 目标 live 事件不含 charge，不复制一套假实时账单动画；保留模拟收费和真实 usage 回放金额。代价：live 收费动画需待后端提供真实 charge 才可支持。
6. 回放使用派生 UTC 时间排序键而不做数据迁移。代价：原文本时间索引不能直接完成该排序，超大 usage 库的性能仍需实测。
7. 全局隐私规则针对 JSON 文本，不是二进制文件/音频内容检测；空 body 和声明非 JSON 的请求按原字节透传。代价：不能据此承诺扫描 multipart 文件中的隐私信息；这与保留既有音频能力同时成立。
8. 未用真实账号运行 Claude/Gemini/Grok 登录、未消耗上游额度，未实测外部 Redis/PostgreSQL 与桌面窄视口视觉；离线组件/进程/HTTP fixture 不能替代这些人工与外部环境验收。
9. 前序在 OAuth 编译期间推进互不重叠的 Gateway 实施，而不是等待编译空转；统一最终全量后再标记完成。代价：中途聚焦测试不能代替跨模块验收，本次已通过后者。
10. 现有 Rust warnings、OCR externalization/eval 和构建包体警告未在本批扩展治理。

## 最终结论

- OAuth、Gateway/Settings、Traffic/replay/simulation 三个子计划的 Tasks 1–5 均完成；已更新各计划勾选和总计划状态。
- 本结论受上列明确能力边界约束，不等于“OT所有功能零差距”、真账号验收或独立review通过。没有剩余已知 Critical/Important；没有本轮新增的待处理 Minor。
- 保留未提交工作区和所有原始验证证据，便于后续用户决定提交。HEAD与annotated tag v0.23.0均仍指向95e4328，版本未变，不启动发布/推送或其他待发送任务。


## 后续补齐记录（2026-12-04）

上述第4/5条是前序缺口，不能作为“完整移植已完成”的免责边界；现已按补齐计划实现 PII 真实推理链和 live 真实费用链。最新实现、RED/GREEN、最终复验和人工未测范围统一见 `2026-12-04-pii-live-charge-completion.md`，前序测试数和源码快照不替代该报告。
