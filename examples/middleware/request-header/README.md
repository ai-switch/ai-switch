# 请求头插件示例

**用途：** 给经 AI Switch 代理的请求增加 `x-ai-switch-example: docs`，演示请求头 hook。该头仅用于联调，请勿把密钥写入脚本或日志。

- 清单：[`plugin.json`](plugin.json)
- 脚本：[`middleware.js`](middleware.js)
- 安装与验证：先按[快速开始](../../../docs/plugins/middleware.md)导入本文件夹，再启用到账号的「请求方向」链。使用受控测试上游检查是否收到该标记头；不要用生产凭据或真实用户请求验证。
- 自动校验：在仓库根目录运行 `pnpm middleware:docs:test`。
