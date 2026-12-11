# 独立桌面版白屏恢复设计

日期：2026-12-09。范围：独立版桌面宿主；不执行旧同步、插件回写、推送或发布队列。

## 1. 背景、批准范围与证据边界

用户已确认「原生自恢复 + 前端错误隔离 + 本地诊断」，目的不是定期重启应用，而是避免界面故障后长期白屏，同时不中断后台网关和服务。

此前本机运行的 0.22.0 实例仍响应且监听本地服务，但没有找到关联配置目录的 WebView2 进程；该目录的 Crashpad 元数据包含 2026-12-02 21:27:28 的 browser 进程崩溃记录。证据支持 WebView2 退出后界面未恢复，但尚不能确定退出诱因；不能据此宣称是内存泄漏、GPU 驱动或磁盘满导致。恢复机制不等于修复 WebView2 自身的所有崩溃。

当前代码确认：

- `src-tauri/src/desktop.rs` 的 `focus_main_window` 只显示旧窗口；没有 WebView2 故障监听或重建。
- `src/main.tsx` 直接渲染 `ApplicationEntry`；只有 Vibe 使用现有 `ErrorBoundary`。
- 锁定版本为 Tauri 2.11.5、tauri-runtime-wry 2.11.4、wry 0.55.1、webview2-com 0.38.2。
- Tauri 2.11.5 的 `on_web_content_process_terminate` 只支持 macOS/iOS，不能作为 Windows 实现。
- `AppState` 和 core runtime 属于应用，不属于桌面窗口。恢复代码不得调用 core 启停、数据库关闭或应用 relaunch。

## 2. 目标与非目标

### 目标

1. 区分渲染进程退出和浏览器主进程退出：前者重载，后者重建窗口/WebView。
2. 恢复后主进程 PID、服务监听器、数据库池和终端管理实例不变。
3. 不打断真正的退出、关闭到托盘、最小化及正常运行时更新流程。
4. 合并重复事件，限制连续恢复；失败时提供不依赖 WebView 的原生提示和托盘重试入口。
5. React 页面异常局部隔离，根级异常有可见提示和重试，不静默卸载整个 UI。
6. 保存有限、脱敏的本地故障元数据，帮助继续定位真实诱因。

### 非目标与禁止事项

- 不定期重启整应用，不默认禁用 GPU，不删除 WebView profile、账号、数据库或缓存。
- 不声称恢复未保存表单、前端内存中的临时输入或页面组件状态。
- 不新增后台网络遥测，不上传转储，不将异常原文、URL、堆栈、账号或请求数据写入诊断文件。
- 本轮不实现跨平台原生自恢复；Windows 之外必须保持可编译，前端错误边界仍可通用使用。
- 不修改既有 0.24.0 版本改动，不更换分支，不处理 GitHub 凭据拦截，不回写插件仓。

## 3. 方案比较

| 方案 | 收益 | 代价 | 选择 |
| --- | --- | --- | --- |
| 定期或故障后重启整个应用 | 实现简单 | 中断网关和终端，掩盖诱因 | 不采用 |
| 只加 React 边界或网页定时器 | 可隔离 JS 渲染异常 | 浏览器进程死掉后 JS 不再运行 | 不单独采用 |
| 原生分级恢复，配合前端隔离与诊断 | 覆盖当前故障形态，保留后台 | 需处理窗口销毁、COM 回调和退出竞态 | 用户已选择的方向 |

以下次数、时限、文件划分和接口是作者的工程细化，不冒充用户逐项指定；实施前提交计划供复核。

## 4. 原生恢复架构

### 4.1 职责划分

新增仅桌面 feature 使用的 `desktop_ui` 模块，内部拆为纯策略、Windows 绑定和限量日志。它独立于 core 业务服务，应用持有一个恢复协调器。非 Windows 绑定为空操作，不引入 Windows crate 到 server-only 构建。

Windows 通过 `with_webview` 在 UI 线程获取 controller/environment，注册 `ProcessFailed` 及可用的 `BrowserProcessExited` 事件。COM 对象只在所属线程使用；跨线程只传可复制的故障摘要、generation 和 AppHandle，不传 COM 接口。

每次重建都有新 generation。所有旧 generation 的回调、定时器、就绪通知都丢弃；释放旧事件 token，避免回调累积和引用环。两个 browser-exit 通知描述同一故障时只恢复一次。正常 `BrowserProcessExited` 仅记录；不能把主动关闭控件产生的正常退出当作新故障。

### 4.2 故障分类

| 事件 | 自动动作 |
| --- | --- |
| 顶层 render process exited | 对当前主窗口 reload |
| browser process exited / 环境异常退出 | 等待失效窗口实际销毁后，以原 `main` label 和配置重新创建 |
| GPU、utility、子 frame、未知子进程退出 | 只记录，交给 WebView2 自身处理；不误重建主窗口 |
| render unresponsive | 记录并提供托盘手动恢复；不因一次短暂卡顿自动销毁用户输入 |
| 正常关闭、应用退出或过期 generation | 不自动恢复 |

`BrowserProcessExited` 是浏览器终止的确认；若平台接口不可用，用当前失败事件和有界销毁等待降级，不无限等待不存在的通知。

### 4.3 有界策略

- 单次只允许一个恢复动作。进程级故障发生于 reload 中时，应使旧动作失效并升级为 rebuild，不能被通用「正在恢复」判断吞掉。
- 滚动 120 秒内最多自动尝试 3 次；延迟依次为 1、3、10 秒。reload 升级为 rebuild 算一次新的动作。
- 每个动作最多等待 20 秒，以本次新文档的前端就绪为成功条件，而不是仅看 `reload()`/`build()` 返回成功。
- 超时或动作失败后安排下一次，reload 失败后的下一次使用 rebuild；达到上限即进入 stopped，停止自动循环。
- stopped 状态下每个失败阶段只显示一次原生提示。托盘始终提供「恢复界面 / Recover interface」，一次点击只发起一次限时手动尝试，不清空自动尝试历史、不开启无限循环。
- 不用 JS 定时心跳判断隐藏/睡眠窗口是否崩溃；系统睡眠不把已失效的 timer 重新排成多个并发恢复。

### 4.4 重建和退出

重建遵循固定顺序：保存窗口状态 → 标记 recovery-in-progress → 注销旧监听 → destroy（不是走 close-to-tray 的 close）→ 收到 `Destroyed` 且 Tauri manager 已移除旧 `main` → 从现有 `WindowConfig` 创建新 `main` → 重新监听 → 等待新文档就绪。

- 不在 COM 事件回调栈中同步 destroy/build；延后到事件循环外执行，不阻塞 UI 线程。
- 新窗口沿用原 profile、权限和窗口配置；不以清空存储或改变 label 规避重建冲突。
- 保留普通窗口的可见性、非最小化时的尺寸/位置、最大化状态。最小化的屏幕外坐标不可写回；隐藏/最小化时恢复不能抢焦点。恢复期间收到托盘显示请求，保存 show-intent，在新窗口可用后执行。
- 临时没有窗口引发的 `RunEvent::ExitRequested { code: None }` 只在恢复等待窗口期间阻止。明确 code 的退出/重启、托盘退出、用户真正关闭，都优先进入 shutting-down，取消待恢复动作。
- 退出处理不得长期持有恢复 mutex，不能阻塞现有 shutdown runtime。真实退出仍走原有资源清理。
- 重建失败后即使没有主窗口，托盘及后台继续存在；托盘可再次恢复或正常退出。

### 4.5 就绪握手

初始自动创建窗口 generation 为 0；重建窗口用 initialization script 注入新 generation。每份文档生成独立的随机 document ID（只用于本地去重，不写日志）。

`desktop_frontend_ready(generation, documentId)` 只接受来自 `main`、当前 generation 的受限参数；reload 必须等到不同于旧文档 ID 的就绪。root 正常界面或可用错误提示完成首次 React commit 后发送一次，StrictMode 重跑不产生多个完成事件。普通 Web/portal 不调用桌面命令。旧页面迟到消息不能完成新动作。

原生等待和 JS 初始化须容忍 setup/首次握手先后顺序；初始就绪失败记录诊断但不引入安装版自动重启。原生故障恢复中，首屏资源加载失败会在 20 秒后失败，不伪装为成功。

## 5. 前端错误隔离

- 在 `main.tsx` 与 `ApplicationEntry` 之间放置宿主级 root wrapper，覆盖 SaaS portal 和管理入口但不侵入它们的功能。
- `ErrorBoundary` 的 root 模式提供不依赖 I18nProvider、query client 或 motion 的双语恢复提示；重试只重挂载 UI，不重启 Rust。
- 对 `ScreenOutlet` 和 persistent screen 都包局部边界，且在边界的子组件里调用 `screen.render()`。在外面先执行再包 JSX 捕不到该异常。
- 页面异常后侧边栏仍可导航；切路由重置页面错误，Vibe after-first-visit 保持既有生命周期。
- 挂载/卸载根诊断监听时对称清理。`error` / `unhandledrejection` 只发送枚举分类，不把每个 Promise 拒绝都当作重新加载条件。
- 不把 Windows COM 恢复逻辑放进共享 shell；不增加 SaaS 到共享 app 层的反向依赖。

界面示意（根错误提示，不依赖出错页面）：

```text
AI Switch
界面发生异常 / Interface error
后台服务不会因重试而重启。
Retrying does not restart background services.
[重试界面 / Retry interface]
```

## 6. 本地诊断与失败提示

使用 `AppPaths::logs_dir` 下 `desktop-ui.log`，每份最多 1 MiB，保留当前和 `.1` 两份；单条最多 2048 字节。序列化由白名单结构生成，固定枚举和长度受限版本字段；不接收任意日志字符串。

允许字段：UTC 时间、应用/运行时版本、generation、事件/动作类型、数值 kind/reason/exitCode、重试序号、成功/失败/超时和粗粒度错误阶段。禁止字段：页面 URL、账号、token、异常 message/stack、COM 错误原文、请求内容和文档 ID。

日志失败不得 panic 或影响恢复。重复辅助子进程通知限量合并，不能频繁同步写文件卡住 COM 回调。

原生停止提示使用现有 dialog 插件，包含「界面恢复失败，后台仍在运行，可从托盘重试」的中英双语信息；不提供自动整应用重启按钮。托盘恢复入口在 stopped、重建中没有窗口等状态仍有效。

## 7. 验证与完成定义

自动化：纯状态机可控时钟测试、Windows 事件类型映射与回调释放测试、假的窗口宿主执行顺序测试、日志大小与内容测试、root/page React 异常测试和 StrictMode 清理测试。

本机验收仅使用独立开发实例：事先隔离数据库、设置、WebView profile 和监听端口，不读取/改写安装版数据。故障注入只按精确 PID/父子链/profile 筛选该实例，禁止按 `msedgewebview2.exe` 名称批量结束其他应用。

分别模拟 renderer 退出、browser 退出、连续故障、隐藏/最小化故障、恢复时点击托盘显示以及恢复时退出。每次确认主 PID、监听端口、数据库池和终端存活不变，UI 就绪且诊断符合预期；最后验证正常退出无重建。若开发实例隔离不能确认，停止进程注入，报告未验收，不碰安装版补证。

前端全量、类型检查、Rust check/test、server-only check、相关发布契约须通过。只能使用 dev 与 AI 两个构建通道，AI 验证统一 `CARGO_TARGET_DIR=target-codex`，物理目录通过分流器查询。

状态：用户已批准方案方向；本文和配套计划待复核，尚未实施。记录故障恢复成功不代表已经找到或消除了浏览器崩溃诱因。
