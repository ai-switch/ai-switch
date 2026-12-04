# 内置脚本协议最终替代审查

- 状态：**审查及限定收口补核均已完成；有 Important 发现，不通过。**
- 已核实基线：main / a6b412b99ff5077669ce188e81f394c0f48ec300。
- 角色：仅补缺失的最终审查；未重做实现或全量验证。
- 执行约束：产品代码只读；未提交、未推送、未使用子代理、未创建构建通道。
- 唯一写入物：本报告。开头最初保存“审查中、非通过结论”骨架，检查点分段落盘，现按委托方要求统一为最终状态。
- 启动/结束时产品文件未有本审查造成的改动；保留父线程两份状态文档修改及已有未跟踪 .zcode/，均未触碰。
- 审查依据：final-review-package.md、final-rulings.md、计划 Review Focus；设计 5.2/7 为权威。未读全量历史 ledger 或整仓 patch。

## 最终结论

- **Critical：无确证发现。Important：1 项（I-1）。Minor：无确证发现。**
- **I-1 应先处理，再收口脚本计划。** 此结论取代分段检查时保存的“尚无确证发现”初步结果。
- 无其他确证发现不表示全面通过；本结论受下方覆盖范围与全部 Declined to judge 限制。

## 已确证发现
### I-1：HTTP 400 的 invalid_grant 被脚本 return 提前返回，绕过既有凭证撤销

- 分类：**Important**。
- 位置：src-tauri/src/services/route_proxy_service/plugin_pipeline.rs:374–381（terminal 判定）；src-tauri/src/services/route_proxy_service.rs:2771–2783（提前返回）、3050–3051（被跳过的撤销）、5881–5887（invalid_grant 明确分类为 Permanent）。
- 可复现输入/前置条件：账号仍为 active；使用显式 v2 pipeline，recovery 为 process，启用 builtin.recovery.retry，config.rules 设为空数组 []；向该账号的普通非 stream JSON 代理发请求，上游返回 HTTP 400，正文为 {"error":{"code":"invalid_grant","message":"refresh token has been revoked"}}。request/response 不配置变换插件。
- 路径：空规则使 retry 的 onFailure 返回 host.retry.stop，即 type=return；classify_proxy_failure 因 invalid_grant/撤销文本判为 Permanent，但 plugin_failure_event 的 terminal 仅检查 401/403 与 context/quota/content/permission 类，遗漏该 400 永久认证失败。should_retry 为 true，于 2771–2783 返回响应，未到 3050–3051 的 mark_route_credential_revoked。
- 用户实际影响：已明确撤销/失效的账号保持可被选择的状态，后续请求继续命中失效凭证；原有永久认证失效结算被普通脚本控制流绕过。已有 401 回归不能覆盖该 400 输入。
- 证据性质：静态、确定的分支复现；本次未启动上游夹具或执行测试，数据库最终状态未实测。不是以缺少测试作缺陷。
- 这是原定 auth/quota 结算补核的发现，不是扩展范围。无需扩大重构；收口时应保持所有既有 Permanent 认证判定在 return 之前得到终局结算。

## 最终覆盖索引

| 核查主题 | 本次直接核对的位置 | 静态判断 |
| --- | --- | --- |
| 来源与特权 | plugin_host.rs:108–140；plugin_middleware.rs:209–285；builtin_plugins.rs:81–134 | OT host 授权需 ID + 精确源码；policy / failure action 不接受借 ID 的自定义源码；descriptor 来自内嵌 catalog，而非配置声明。 |
| Effects 与资源界限 | plugin_actions.rs:14–48；plugin_js_host.rs:51–89、99–158、175–251、299–418、420–471 | Effects 数量/能力/禁用 action 校验；body wire effects 阶段隔离；错误返回原值。64MiB 限制是 QuickJS heap，不能据此推导整个宿主进程或 native buffer 总内存限制。 |
| SSRF | plugin_middleware.rs:424–580 | DNS 全地址批准后固定解析；无代理/无 redirect；HTTP(S)、无 URL 认证、3 秒、16MiB；检查 IPv4、IPv6、mapped IPv4 拒绝分支。 |
| request / header / wire | plugin_pipeline.rs:3–175；主代理脚本定向 diff 中请求构建接入点（约 7369–7459、7594–7697） | header 生命周期与账号认证分离；禁止敏感/transport header patch；wire 位于实际发送前；显式 v2 不重复套用对应 legacy transforms。 |
| response / SSE / privacy | plugin_pipeline.rs:177–348；主代理定向 diff 的实际响应/stream 接入点（约 1894、2002、2409、2637）；必要转发函数 3946–3962 / header 过滤 10370–10381 | 请求记录带到真实响应；SSE 按 block/event 处理而非请求期假执行；最终转发移除 Content-Length 等 transport header。 |
| recovery / health / auth / quota | plugin_pipeline.rs:350–487；主代理 2990–3055、5993–6046；route_credential_repository.rs:1813–1879 定向 diff | request replacement 有来源、阶段、object body 和已使用 ID 限制；普通 health override 走 transient 入口，认证撤销/硬额度仍有独立终局结算。 |
| policy 默认值 | builtin_plugins.rs:301–355；plugin_middleware.rs:261–295 | 显式 v2 先用禁用 retry/cooldown/continue/failover 的默认 policy；仅合并受来源检查的 patch，反序列化/validate 不通过保留安全值。 |

## Declined to judge

1. 不对整仓、主代理未变更区域、所有分支组合给出逐行或端到端通过证明；只审上述脚本相关差异及必要调用点。主代理 diff 输出个别长批次曾截断，已对关键接入/结算点回查，不声称其全部 668 行 diff 均逐字覆盖。
2. 不重跑全量构建、前端或 Rust 测试；本次也未运行定向测试或主动网络请求。既有 1359 / 2573 / 13 ignored 仅是委托信息，不是本次执行结果。
3. 不对所有 manifest fixture 的 OT 行为等价、所有 legacy/Rust middleware/SaaS 组合做独立验收；只核对 catalog alias、相关调用路径及少量定向测试源码。未重新遍历 26 个 source fixture。
4. 不对真实公网 DNS rebinding、系统特殊路由/NAT64、代理环境、上游服务器差异、长时间多分片 SSE、隐私占位符跨事件恢复、并发与 native 内存/CPU 峰值作实测安全保证。这里列出的是未验证边界，不是已确证缺陷。
5. 认证/硬额度的独立结算已静态核查；未对所有 HTTP/语义错误体、bridge 和 stream 组合逐一复现。不能以一个 401 测试替代所有终局路径的动态证明。
6. 不审后续 OAuth / Gateway / Traffic 子计划，不提出跨计划发现或无界重构建议；不把缺少测试本身当成生产缺陷。


## 收口补核证据与边界

- 仅补查主代理变更调用点、认证/硬额度结算顺序与直接依赖，未继续扩展特殊地址研究。
- I-1 规则侧直接证据：failure_rules/ot.rs:191–204 对空规则返回 action=return；builtin.recovery.retry.js:17–22 将其转为 host.retry.stop；sdk.js:11 将 stop 固定为 type=return。显式 config.rules=[] 覆盖内嵌默认规则，故复现不依赖规则匹配猜测。
- 最小配置示意（账号其余字段沿用现有有效配置）：

```json
{"pipeline":{"version":2,"request":{"mode":"process","chain":[]},"response":{"mode":"process","chain":[]},"recovery":{"mode":"process","chain":[{"id":"builtin.recovery.retry","enabled":true,"config":{"rules":[]}}]}}}
```

- 普通 POST /v1/chat/completions 请求可使用 {"model":"test","messages":[]}；上游固定返回 HTTP 400 与 I-1 所列 JSON 即形成上述静态路径。本次未实际启动 HTTP fixture、未实测数据库状态。
- 硬额度已补核：主代理 2145–2149 将 opening definitive quota 交给 prime failure；2293–2332 先调用 handle_stream_prime_failure 再处理脚本 return；该函数 4242–4261 独立调用 record_definitive_quota_failure 并约束队列。缓冲响应 2990–3022 也有独立 quota 结算。本次没有确证它被普通 health override 覆盖；未声称覆盖所有语义错误体组合。
- 普通 health policy override 只从主代理 5993–6046 进入 repository transient 事务；repository 仅新增入口与 policy 选择，未改撤销或 definitive quota API。问题 I-1 在它之前的控制流，不在 repository override 本身。
- 原 401 invalid_grant 测试（plugin_pipeline_tests.rs:570–593）只验证 401；plugin_failure_event 对 401/403 标 terminal，因此不能推导 400 同样得到撤销。

## 假设与未运行验证

- 本次只进行了静态审查、定向 Git diff/源码读取与报告回读，没有执行测试、构建、格式化、网络探测或数据库复现。
- 前端 1359、Rust 2573 passed / 13 ignored 为委托方提供的既有验证数据，本次未复跑，不据此判定通过。
- 资源限制是所读入口中的实现属性；未据此推定 native 操作总内存、并发与整个宿主进程硬限额。
- 特殊 IP 没有已确证漏洞，不能提供诚实的漏洞复现输入；维持上文 Declined 限制，不列猜测发现。

## 归档结语

**审查完成：1 项 Important；不通过，需先处理 I-1。** 覆盖与全部 Declined/未运行限制均为结论组成部分。本报告不要求父线程重跑原始全量验证，也不授予修改产品代码、提交或推送的权限。