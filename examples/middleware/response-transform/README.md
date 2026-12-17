# 响应内容转换示例

**用途：** 从 JSON 响应对象移除顶层 `debug` 字段，其余内容保持原样；不处理非 JSON 响应或流事件。

- 清单：[`plugin.json`](plugin.json)
- 脚本：[`middleware.js`](middleware.js)
- 安装与验证：按[快速开始](../../../docs/plugins/middleware.md)导入本文件夹，并将其添加到「响应与异常 → 响应内容」。用受控测试上游返回 `{"output_text":"hello","debug":true}`，确认客户端收到的 JSON 仍有 `output_text` 且不含 `debug`。
- 自动校验：在仓库根目录运行 `pnpm middleware:docs:test`。
