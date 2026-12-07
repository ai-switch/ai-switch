# PII 原生推理与 live 真实费用补齐计划

> 续接会话 98，沿用已批准的 OT-first/SaaS 解耦设计；本计划只补两个已确认缺口，不重做既有五个子计划。

**目标：** 独立版真正加载本地 PII 模型并接入请求脱敏/响应还原；live 流量从真实上游结算携带费用到完成事件和短时动画。未完成前不得再声称“完整功能对齐”。

**绑定设计：** `docs/superpowers/specs/2026-12-02-otools-sync-saas-decoupling-design.md`。

## 全局约束

- 在 main 的既有未提交工作区接续；保护所有旧改动、原 RED/GREEN 证据和 `.zcode/`，不创建分支/worktree。
- 源仓只读，冻结到已批准的增量终点，不追新提交。
- 不提交、推送、升版本、打 tag 或发布。不格式化主代理巨文件。
- Rust 仅 `CARGO_TARGET_DIR=target-codex`，沿用本机分流器；不并行运行 Cargo、不创建第三通道。
- PII 默认关闭、只使用用户显式下载且校验过的本地 artifacts，不在请求中联网下载。
- 费用动画只显示 upstream 明确币种/正金额；不写账、不修改余额、不引入 SaaS 计费逻辑。

## Task 1：live 费用后端事件

**文件：** `models/route_pool.rs`、`services/route_proxy_active_attempts.rs`、`services/route_proxy_service.rs` 及其已有 fixture 测试。

**接口：** `RecordedCharge { amount_micros: i64, currency: String }`，`RecordedCharge::from_usage(&RouteUsageBreakdown)`；guard 的 `finish_with_charge(self, Option<RecordedCharge>)`。

- [x] 先写失败测试：仅 upstream + USD/CNY 对应正金额可形成 charge；估算、无币种、错币种、0/负数排除；显式结束只发一次、drop/clear 无费用、clear 后晚到不重发。
- [x] 运行定向 Rust tests 保存 RED，确认失败来自尚缺实现。
- [x] 实现 charge DTO/guard；非流式与流式在真实结算点消费 guard，失败路径保留 RAII。
- [x] 通过真实本地 HTTP/SSE fixture 检查两条生产链完成事件，再运行定向 GREEN。

## Task 2：live 费用前端消费

**文件：** `api/types.ts`、`trafficState.ts`、`useTrafficActivity.ts`、`TrafficScreen.tsx` 和对应 tests。

**接口：** event 可选 charge；reducer 增加 accepted；hook 输出有界 recentFinishes（上限32，含 receivedAt）。

- [x] 先写失败测试：重复 sequence 不重复记录；gap/epoch/snapshot 不补造历史费用；仅 accepted finish 动画。
- [x] 再覆盖明确币种/安全整数、退出live/模拟器/hidden/卸载时清理，结束账户不在pool仍可显示。
- [x] 观察前端 RED；实现事件缓冲与短时动画，不回退现有 replay/simulation/声音/余额。
- [x] 定向 Vitest 和 typecheck GREEN。

## Task 3：PII artifacts 与真实推理引擎

**文件：** `services/pii_model/{manifest,download,decoder,runtime,mod}.rs`、Cargo 配置/锁文件。

**接口：** 保持现有 async status/warm/download/delete 命令；增加真正加载/检测接口，输出 UTF-8 字节区间的带置信度 ModelSpan。

- [x] 先写失败测试：空目录不能 runtime_available/预热成功；BIO阈值、窗口去重、CJK/emoji边界；archive path traversal/link拒绝，正确动态库路径；固定 artifacts pins。
- [x] 观察 RED；添加固定 ort 动态加载/tokenizers/tar 依赖，不构建期下载 ONNX runtime。
- [x] 解压仅校验后的 archive；模型/session/tokenizer/labels 真正加载、滑窗推理、BIO解码、并发互斥。
- [x] 失败状态不回显用户文本；冷却、idle卸载、delete/shutdown释放；缺模型/关闭安全降级。
- [x] 用离线 tiny ONNX/tokenizer fixture 验证 session.run 到 spans，不将 mock inference 作为真实模型验收。

## Task 4：PII 请求与设置集成

**文件：** `privacy_mask_service.rs`、`route_proxy_service.rs`、settings model/service、PII 设置 UI 及 tests。

- [x] 先写失败测试：开关/阈值持久化和校验；模型命中变占位符，响应还原；关闭/缺模型/失败不阻塞已有规则；multipart和空body不回退。
- [x] 观察 RED；接入已有 placeholder/records/restore/audit，保持独立版与 SaaS 权限边界。
- [x] UI真实展示运行状态、开启/阈值控制，不用“预热成功”掩盖加载失败。
- [x] 定向 GREEN，再全量前端/Rust、typecheck/build/rust:check/server:check/manifest/diff-check。（最终全量均通过，见验收报告）

## Review Focus / 收尾

- 用户文本永不写入推理错误，动态库路径只来自校验后的私有目录；不扩大 Web 管理权限。
- tokenizer offsets 以真实 CJK/emoji fixture 验证，不照抄源版字符/字节假设。
- PII 模型真实 fixture 与完整下载大模型手工验收分开如实记录；不默默下载大模型。
- 完成事件不可重复、不可用估算冒充扣费；动画和 recentFinishes 有界且隐藏/切模式清理。
- 作者复核与实际自动化结果记入本计划 ledger；不宣称未发生的独立审查。
- [x] 修订原验收过满结论，保存本轮 RED/GREEN 和最终未完成项（如有），不抹历史日志。（已保存全部RED/GREEN与最终结果）


## 2026-12-04 最终审查修复轮

已实际完成一次 fresh-context 只读审查（Bernoulli）。审查发现 7 项 Important、无 Critical；均由作者补真实失败回归后整改，不把审查意见本身当“已通过”，也未伪称 reviewer 已做第二次复核。

- [x] 原文坐标合并模型/规则覆盖范围，模型来源保留到最终占位符，防止审计姓名前缀泄漏。
- [x] 普通无pipeline账号同样恢复全局映射；JSON逐字符串恢复，正确转义引号、反斜杠与换行。
- [x] 按 Responses item/content/channel、Chat choice/tool、Claude block 保留有界占位符前缀；EOF/终止/错误flush字面尾缀，不跨通道拼接。
- [x] 请求局部共享映射接收续写新records，不使用跨请求全局表。
- [x] 每次实际上游请求独立 observer/usage/账号/完成guard，A/B各自结算、同账号两轮也只各记一次；最初账号的续写预算和健康语义保留。
- [x] 无币种 `cost_micros` 不再被推断为USD费用；兼容原usage数值，不用估算造动画。
- [x] 有费用动画的池外账号优先占用现有可见行，仍保持12行上限，动画结束恢复原排序。
- [x] 作者附加：真实模型预热纳入敏感命令权限；受限transport与mobile pairing token拒绝。

最终证据：代理33 passed/1 ignored；显式ORT PII 44 passed/0 ignored；续写55 passed/0 ignored；前端136 files/1445 passed，typecheck/build exit0，manifest64 passed；Rust全量2655 passed/20 ignored，rust:check/server:check均exit0。以 `../../validation/2026-12-04-pii-live-charge-completion.md` 的最终表为准。未提交/推送/发布。

2026-12-05补充默认直通兼容回归：无pipeline且隐私records为空时原始chunk不等SSE封帧、不改CRLF，续写新增records仍可激活恢复。已观察真实超时RED，最后定向及完整复验均通过。

最后定向复验结果：final-proxy-green-3.log 33 passed/1 ignored；final-pii-native-green-2.log 44 passed/0 ignored。默认关闭直通与续写动态启用均已GREEN，最终Rust全量及两个check均通过。

## 关闭记录（2026-12-05）

Tasks 1–4及审查整改全部完成。最后代码冻结96文件并通过哈希复核；验收报告包含完整套件、5项已显式执行的真实ORT ignored测试、人工未测边界。保持main/95e4328/v0.23.0与未提交工作区，不提交、不推送、不发布，不删除原证据。
