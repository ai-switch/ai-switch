# PII 原生推理与 live 真实费用补齐验收

计划日期：2026-12-04；最终修复与复验续接到2026-12-05。状态：本批两个补齐项、独立审查发现的7项Important及附加权限/直通兼容问题已完成实现与自动化复验。未提交、推送或发布。

## 范围与约束

本批续接会话 98 的两个明确缺口，绑定 `../superpowers/plans/2026-12-04-pii-live-charge-completion.md`；不重做已验收的五个子计划，不追冻结终点之后的源提交，不执行历史排队的提交/发布任务。仍在 main / 95e4328 上，保留前序未提交改动、所有 RED/GREEN 证据和 `.zcode/`（不读取、不修改、不暂存）。Rust 全部使用既定 AI 逻辑通道 `CARGO_TARGET_DIR=target-codex`，不并行 Cargo、不新建第三通道，未格式化主代理巨文件。

## 已实现的两个补齐项

### PII 真实链

- 用户显式下载和校验固定 artifacts 后才可加载本地 ONNX Runtime CPU 会话；请求不会下载，构建期也不下载运行库。默认关闭、阈值默认 80%，设置/导入/持久化/desktop/Web 共用字段和校验；镜像参数在实际下载入口再次校验。
- 真 tokenizer 编码、特殊 token 后处理、重叠滑窗、Session::run logits、BIO 置信度和窗口合并；以真实中文/emoji fixture 验证使用字节 offset。短姓名不会因文本不足八个字符而被跳过。
- 请求经已有全局隐私入口应用模型命中，复用原 placeholders、per-request records、非流式及跨合法SSE delta恢复和审计。regex 关闭时模型仍可单独工作；缺模型/故障/超出检测上限退回已配置的规则，二进制音频、multipart、空 body 不退化。模型审计不持久化原文前缀。
- 原生库先做兼容 ABI 预检，错误使用固定脱敏信息，加载失败不会 panic 或污染 ort 首次路径。推理互斥、三次失败冷却、空闲十分钟卸载会话；非法超大请求不当作模型故障计数。
- Windows/ort 将原生库映射保留至进程结束：采用 data/pii-runtime 下的内容寻址代码缓存，只有经固定 archive 校验/解包的生产字节才能进入。禁用/idle/delete 释放模型会话；delete 移除 pii-model 中全部模型、tokenizer、archive 和解包文件，但不试图删除进程映射的代码缓存。缓存不含模型或用户文本，不能据此继续检测；这不是假删除成功。
- 下载取消能中断尚未返回的网络 fetch；下载前即暴露 downloading 状态，累计进度不在文件之间清零；失败/取消/解包失败有一致状态、无原始 URL/凭据诊断，显式安装后失效验证缓存。

### live 真实费用链

- 真实上游 usage 明确标记 upstream、币种 usd/cny、对应金额为正，并成功写入 usage 后，guard 才发出唯一带 charge 的 finished 事件；不估算、不猜币种、不借 live 动画写账/改余额或混入 SaaS 结算。
- 非流式与 SSE 都在结算后完成活动；续写仅在确认 continuation plan 后按该次上游usage结算旧attempt，再注册新attempt。停止、遗弃 stream、clear 后晚到 guard 均不伪造费用、不重复结束。
- 前端只消费同一 epoch 的连续 accepted finish；重复、gap、快照已吸收的历史、退役 epoch 不补造动画。recentFinishes 上限 32、seen keys 上限 256，动画/timers 上限 32，金额为安全正整数且币种明确；hidden、切换 replay/simulation、卸载时清理，不返回补播。结束账号不在当前池时可暂时显示本次费用。

## RED / GREEN 证据

证据目录：`.superpowers/sdd/2026-12-04-pii-live-charge-completion/`，保留前序原始失败日志。

- `pii-integration-red-2.log`：短姓名审计原文泄漏；`pii-audit-green.log`：对应修复通过。
- `pii-native-red.log`：短文本漏检、原生 loader panic、Windows 已映射 DLL 阻止删除；`pii-native-green-1.log`：24 项通过（此阶段仅helper级代理集成，完整forward_request链见final-pii-native-green-2.log）。
- `pii-lifecycle-red.log`：4 个断言失败，定位 stalled fetch 无法取消、错误状态泄漏、镜像入口漏校验和大请求误触模型故障；`pii-lifecycle-green-1.log`：29 项全通过（含显式运行的 4 项真实 ORT 测试、idle 真实释放）。
- `live-backend-red.log`、`live-backend-green-1/2.log` 记录缺失 charge、SSE 提前 drop、续写重复活动；`live-backend-green-3.log`：19 项通过，含本地 HTTP/SSE 真实结算、两类写账失败不发 charge。
- `live-hidden-buffer-red.log` 到 `live-frontend-green-2.log`：隐藏时缓冲费用不在返回页面后补播，3 文件/50 项通过。
- `pii-settings-red.log` 到 `pii-settings-green-2.log`：设置实际保存和校验，2 文件/34 项通过。

## 当前已确认的最终检查

| 检查 | 结果 |
| --- | --- |
| 前端全量 | 136 文件 / 1445 passed（final-frontend-full.log） |
| typecheck / build | 均 exit 0（final-typecheck.log / final-build.log） |
| 发布清单测试 | 64 passed（final-manifest.log） |
| PII 定向及真实 ORT | 44 passed / 0 ignored（final-pii-native-green-2.log，显式include-ignored，含full-forward JSON/SSE） |
| 代理活动/费用后端定向 | 33 passed / 1 ignored（final-proxy-green-3.log；此ignored已在上述ORT批次实际执行） |
| 既有与新增续写回归 | 55 passed（final-continuation-green.log） |
| Rust 全量 | 2655 passed / 20 ignored；main及doc-tests通过（final-rust-full-2.log） |
| rust:check / server:check | 均 exit 0（final-rust-check-2.log / final-server-check-2.log） |
| 差异/源码冻结 | git diff --check exit 0；96个产品/测试/config文件哈希一致，未跟踪文本空白与fixture生成器语法检查通过 |
| 最终只读审查 | 已实际完成一次fresh-context审查：7项Important、无Critical；作者单轮整改并回归，无第二次reviewer批准 |


## 最终审查修复内容

1. **原文覆盖范围不缩水：** 规则匹配和模型spans都先使用原文坐标，再求覆盖并集统一生成占位符。合并后的模型来源仍附在最终占位符上，审计不会重新记录短姓名原文前缀。
2. **无插件账号也还原：** 全局隐私恢复不再受“是否配置显式pipeline”控制。JSON解析为值后逐字符串恢复，再序列化，原文中的引号、反斜杠、换行不会破坏JSON。
3. **跨SSE增量可还原且有界：** 按Responses item/content/summary/channel、Chat choice/tool、Claude block分别保留已知占位符的真实前缀；最多128个pending通道，每通道后缀小于占位符长度。普通未知括号直接透传，达到通道上限先flush字面尾缀，EOF/失败/终止不吞掉未完成前缀。终止delta携带最后文本时先恢复再结束；done只结束自己的内容通道；补发尾缀保持sequence单调。
4. **续写恢复上下文：** 初始响应和续写共享同一请求局部映射，续写重新脱敏的新records在响应继续前合入；不使用跨请求全局映射。
5. **按次记账与费用归属：** 每次实际上游请求独立记录credential/observer/usage/完成guard。A轮切流前消费A的guard并结算，B无价格不继承A金额或币种；同账号两轮也分别恰好一次。原账号的续写策略、预算及既有健康处理语义保持不变；SaaS不注册本live guard，不把动画当计费账本。
6. **不假定币种：** `cost_micros`仍兼容原usage数值，但没有明确币种时不推为USD完成费用；HTTP和SSE都验证无币种及EUR不生成charge、typed USD/CNY正确生成。
7. **池外动画可见：** 费用账号在viewport裁剪前优先排序，不增加原12行上限，动画结束恢复原排序；隐藏、模拟、replay、卸载不补播。
8. **默认关闭不影响直通：** 没有pipeline、没有隐私records时保持原始chunk直通及CRLF，不等待SSE封帧；续写之后首次新增records仍可按事件边界激活恢复。对应RED为final-inactive-stream-red.log；final-proxy-green-3.log及最终完整验证已通过。
9. **预热权限：** 真正执行原生加载的`warm_pii_model`纳入敏感命令；受限transport返回404、mobile pairing token返回401，管理权限边界不放宽。

审查证据及逐项RED→GREEN：`.superpowers/sdd/2026-12-04-pii-live-charge-completion/final-review.md`。独立审查发生在修复前；上述整改结论来自作者的实际回归与最终套件，**不是伪称reviewer复审通过**。

## 真实 fixture 与人工验收边界

- tiny ONNX Gather 模型、tokenizer 与 labels 位于 `src-tauri/src/services/pii_model/fixtures/`，生成器只用 Python 标准库，确定性识别“张三”；它是真 ONNX 运行链验证，**不是训练好的生产 PII 模型，不能证明识别质量/召回率**。
- 本机显式用官方 Microsoft.ML.OnnxRuntime 1.22.0 NuGet 的 Windows CPU DLL 跑测试；该包及 DLL 仅在 ignored 证据 scratch 中，不加入产品或放宽生产 archive pin。包 SHA256：d571e63a2329baacb713f441e65ad75284de354db6e1ac435fe4bebbb417986a；DLL SHA256：579b636403983254346a5c1d80bd28f1519cd1e284cd204f8d4ff41f8d711559。生产仍只使用固定 manifest。
- 没有默默下载完整生产 PII 模型，没有开启用户设置，也没有消耗真实上游账号额度。本机仅执行 Windows 原生链；Linux/macOS 原生加载、真实完整模型质量、官方大包网络可达性、真 OAuth 账号、外部数据库和窄视口视觉仍需相应环境人工验收，不拿 fixture 冒充。
- 既有 Rust warnings 及 OCR/build 相关警告未在本批扩大治理。保留源码哈希快照供最终复核；前序70文件及本批审查前88文件快照只证明当时状态，不能证明修复后结果。修复后最终验证冻结了96个产品/测试/config文件（verification-source-snapshot-final-run.json），已在最终全量启动后及收尾两次逐文件比对一致；原快照另存before-review与before-inactive-stream，不覆盖原始证据。


## 最终结论（2026-12-05）

- 本补齐计划Tasks 1–4及一次最终只读审查后的整改均已关闭；无本批剩余已知Critical/Important，不将旧实现缺口继续当作免责边界。
- Rust默认套件20项ignored中，本批5项真实ORT测试已在44项专项中用显式DLL实际执行通过；其余是前序外部服务/真实账号/诊断/子进程fixture等受条件限制的项目，不谎称默认套件已执行全部ignored。
- 独立审查实际完成于修复前；整改经作者RED→GREEN和最后完整套件证明，没有第二次独立reviewer批准。完整生产模型质量、其他操作系统及真实账号/外部服务等仍按上述人工边界列出，不等于所有OT功能、平台或真实环境零差距。
- 最终产品/测试/config源码哈希见`verification-source-snapshot.json`（96文件），逐项结果索引见`verification-results-final.json`，均在上述证据目录；旧快照和所有原始失败日志保留。
- main、HEAD及annotated tag v0.23.0仍指向95e4328；应用版本未变，未暂存、提交、推送、打新tag或发布。前序工作区改动和.zcode未被清理，不启动后续排队任务。
