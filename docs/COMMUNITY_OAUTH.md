# 朱峰社区桌面授权

桌面端从应用数据目录读取 `community-oauth.toml`。站方注册好原生客户端及回环回调后，填写站方提供的路径和公开客户端 ID。文件不存在时，用户仍可用账号密码登录。

```toml
[community]
client_id = "<站方登记的公开客户端 ID>"
authorization_path = "/<站方授权路径>"
token_path = "/<站方令牌交换路径>"
scope = ""
```

GitHub 通过社区自己的账号关联服务接入。准备好站方的 GitHub 授权代理后，可用同样的字段添加 `[github]`。

客户端用系统浏览器发起授权码流程，监听随机端口的 `http://127.0.0.1:{port}/oauth/callback`，校验 `state`，用 PKCE S256 交换授权码。授权及交换路径必须属于社区站点。交换响应需要设置现有社区会话 Cookie，并在 JSON 的 `user.username` 中给出社区账号。站方也可提供现有会话所需的 `agent_api_key` 和用户 ID。桌面端复用 Windows DPAPI 存储会话。

[OAuth 2.0 for Native Apps](https://www.rfc-editor.org/rfc/rfc8252) · [Proof Key for Code Exchange](https://www.rfc-editor.org/rfc/rfc7636)
