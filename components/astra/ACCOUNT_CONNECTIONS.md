# 账号连接核对

依据 AstraAgent 与原朱峰项目的实现、公开文档和接口定义。生产数据、浏览器档案、账号库和密钥没有进入拆分目录。

## AstraAgent

| 类型 | 入口与作用 | 迁移要点 |
|---|---|---|
| 本地个人档案 | `local_account.py` 和 `/api/profile`。昵称、头像、自定义指令和是否使用记忆是本机偏好 | 资料可独立于模型授权实现。资料注入和记忆发送由用户控制 |
| 本地工作台访问 | `security_core.py`、`backend.py` 的分发与 Cookie 签发。启动令牌使用 DPAPI，受保护 API 检查本地来源及应用令牌或会话 Cookie | 朱峰桌面继续走自己的私有 WebView 协议，HTTP 入口继续使用自身 Bearer 鉴权 |
| API 提供商 | `/api/providers` 与模型设置接口。已存配置通过 Windows DPAPI 保护 API Key，读取时只公开脱敏字段及 `has_key` | 接入可复用服务商/模型选择界面。凭据来源和存储由朱峰 Rust 宿主管理 |
| OpenAI OAuth | `openai_oauth.py` 和 `/api/openai-oauth/*`。通过用户授权、回调及 PKCE 建立连接，验证身份，令牌由 DPAPI 保存。连接后登记 OAuth 提供商，断开清除本机记录 | 这是独立于 API Key 的连接方式。部署前需核对目标服务公开的客户端注册、作用域和回调支持 |

相关定位：`local_account.py:17`、`security_core.py:162`、`backend.py:1446`、`backend.py:1500`、`openai_oauth.py:74`。

## 原朱峰智能体无限

| 类型 | 入口与作用 | 迁移要点 |
|---|---|---|
| 朱峰社区账号 | `public/js/app-zf3d.js` 连接本地 `/api/zf3d/login`，后端再与社区站点交互。登录结果以社区会话 Cookie 保存，本地 UI 可查询登录状态和余额 | 社区登录、签到和余额走社区适配器。心跳和数据发送需要独立的明确同意 |
| 浏览器登录态、i 授权 | `server/routes/mixin_loginstate.py`、`server/browser_plugin/login_state.py` 和 i 授权路由管理站点会话、浏览器档案和授权任务 | 这些是目标站点的独立会话。接入时用新的隔离档案，在对应站点重新登录 |
| 手机和电脑配对 | `public/js/remote/app-remote.js` 与 WebSocket 服务。由用户生成限时一次性配对码 | 配对、设备权限和断开单独建立，与社区账号连接分开 |

相关定位：`public/js/app-zf3d.js:58`、`server/routes/zf3d_login.py:75`、`server/routes/zf3d_login.py:175`、`docs/使用帮助.md:201`。

## 拆分结果

配置器可以离线生成模型配置和路由目录。登录部分是静态代码核对，本次没有执行真实登录，也没有把旧会话和凭证移到 Rust 工作台。
