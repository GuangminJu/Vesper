# Vesper

Vesper 由 Rust 内核和 Windows 桌面工作台组成。桌面工作台内嵌 WebView2，在同一进程里调用 JSON-RPC。也可通过命令行运行内核或提供浏览器工作台。

## 现在有什么

- Cargo workspace，按 `core / storage / providers / tools / kernel / cli` 分层。
- SQLite 持久化会话、运行、消息、事件序列、审批和工具审计。
- OpenAI 兼容与 Anthropic Messages 两套 Provider。
- 异步 ReAct 循环：模型调用、工具循环、轮数/Token/超时限制、重复调用检测、取消。
- 工具注册表与安全边界：工作区路径、禁用目录、写入/命令审批、输出截断。
- JSON-RPC 2.0 HTTP 契约，CLI 可直接跑任务。
- 持久任务调度、cron、重试、守护与健康检查。
- 本地记忆、FTS 检索、文档切分、向量索引与 RAG 接口。
- Chrome CDP 客户端、浏览器资料目录与启动参数。
- Windows 桌面自动化：窗口、剪贴板、按键、截图、进程。
- 媒体探测、转码、TTS Provider、图片处理与安全下载。
- Telegram/Webhook/外部路由/MCP 网关。
- 五子棋、围棋、中国象棋、小镇、赛事、脚本与迷宫逻辑。
- 备份、回收站、审计链、保险库、发布签名与更新验证。
- 插件 manifest、能力声明、状态持久化与进程宿主。
- 单元测试与端到端内核测试。

## 快速开始

请使用当前 Rust stable 工具链。Windows 可使用 MSVC + Visual Studio Build Tools，或 GNU 工具链 + MinGW-w64 GCC。

### Windows 工作台

双击项目目录里的 `Vesper.exe` 打开便携版。安装版使用 `dist` 中的 `Vesper-Setup-*-x64.exe`，安装后从开始菜单打开。新安装的配置、工作区和本地数据位于 `%LOCALAPPDATA%\Vesper`，升级和卸载时保留。已有便携版可以继续原地使用，也可通过 `Vesper.exe --config <原配置的绝对路径>` 启动安装版并沿用相同数据。

运行 `pwsh -File ./scripts/package-desktop.ps1` 更新便携版。生成安装包时，传入 Inno Setup 6.7.4 的 `ISCC.exe` 和微软签名的 Evergreen Bootstrapper。

```powershell
pwsh -File ./scripts/package-desktop.ps1 -Installer `
    -Compiler 'C:\Program Files (x86)\Inno Setup 6\ISCC.exe' `
    -WebView2Bootstrapper 'D:\Downloads\MicrosoftEdgeWebview2Setup.exe'
```

安装器在检测不到 WebView2 Runtime 时启动自带的 Bootstrapper，此时需要联网。设置的「关于」显示应用版本、运行环境和更新内容。桌面窗口打开满三小时后提醒休息一次，刷新界面不重置计时。

安装器的简体中文资源保留了 [Inno Setup 6.7.4 上游翻译](https://github.com/jrsoftware/issrc/blob/is-6_7_4/Files/Languages/Unofficial/ChineseSimplified.isl)。Bootstrapper 用法见 [Microsoft WebView2 发行说明](https://learn.microsoft.com/en-us/microsoft-edge/webview2/concepts/distribution)。

首次启动生成 `config.toml`，并打开使用引导。登录朱峰社区后，可在输入框的模型菜单里选用账号下发的社区模型。侧栏「个人信息」可设工作台显示名、默认社区模型和编程偏好，也提供社区积分、签到和余额网页入口。早期桌面版保存的会话需要重新登录一次以取得模型凭据。

也可在「设置 → 账号 → ChatGPT 账号」使用 OpenAI 官方 Sign in with ChatGPT 开源应用流程登录。桌面端通过系统浏览器完成动态客户端注册、PKCE 授权码交换和本机回环回调；请求 `openid profile email offline_access resource.invoke chatgpt.tokens.use.direct` 权限，并把凭据保存在当前 Windows 用户保护的本机账号库中。当前测试覆盖本地模拟授权、令牌校验和账号操作；真实 ChatGPT 账号登录及服务端批准状态未在此发行构建中实测。

自配模型的密钥可以由环境变量提供，也可以在窗口中点「配置模型」填写。窗口内输入只用于本次进程。使用 `朱峰智能体.exe --config custom.toml` 可打开另一份配置，配置中的相对路径以该文件所在目录为基准。「工作区设置」可配置 coding 目录、文件写入和命令权限，后两项仍需逐次审批。保存后重新打开工作台即可生效。

侧栏中的「模型配置器」沿用 AstraAgent 的服务商卡片、编辑弹窗和模型列表。点选模型即可设为该服务商的默认模型。服务商保存后返回工作台，模型菜单会重新读取配置。输入框点模型名可打开 Astra 的思考面板，再点面板中的模型名即可搜索和切换接入。支持 Chat Completions、Anthropic Messages 和 Responses。

迁移另一套 Astra 本机配置时，关闭工作台，再从 PowerShell 运行以下命令。相同 ID 保留 Rust 版已有配置。可由当前 Windows 用户解锁的 API 密钥保持 DPAPI 加密并绑定原接口地址。OpenAI 和 Claude 的显式缓存以及厂商推理参数通过 Rust 协议适配生成，模型返回的原生推理状态保留在当前工具循环的内存中。Astra 服务商中原有的 OAuth 登录态不会被导入；ChatGPT 官方账号需按上方说明在 Vesper 里单独登录。

```powershell
Start-Process -FilePath .\Vesper.exe -ArgumentList '--import-astra', '"G:\AstraAgent\data\providers.json"', '--import-report', '"target\astra-import-report.json"' -Wait -WindowStyle Hidden
```

「设置 → 外观」可以分别为浅色和深色保存颜色，并切换主题、字体、字号、主页光晕与动效。「设置 → 通知」管理首次使用介绍和随新版发布的功能提示。

无限画布支持拖卡片、平移、滚轮缩放、小地图、便签和会话卡片。可以用 JSON 导入旧版 `chatBoxes` 或节点列表中的标题和坐标。导入的会话卡首次打开会建立新会话。旧对话内容需另行迁移。

要迁移原安装中的会话和画布关联，使用以下命令。重复执行会补齐新记录。迁移后的历史和画布可先浏览，配置模型后可继续聊天、添加团队成员和通过风筝派发任务。

```powershell
target\debug\zf.exe import-legacy --source 'G:\朱峰智能体无限' --config .\config.toml
```

设置里可以切换简体中文与英文，选择浅色、深色或跟随系统。会话、运行、记忆及自动任务保存在配置的数据目录，项目分组、提示模板和界面偏好保存在桌面工作台的专用 WebView2 配置目录。自动任务在工作台连接内核后调度。旧版功能接入情况见 [桌面工作台迁移](docs/DESKTOP_MIGRATION.md)。

### 可选的 HTTP 服务

```powershell
# Run from the Vesper source directory.
cargo run -p zf-cli -- init
$env:OPENAI_API_KEY = "你的密钥"
$env:ZF_ADMIN_TOKEN = [guid]::NewGuid().ToString("N")
cargo run -p zf-cli -- doctor
cargo run -p zf-cli -- serve
```

启动后打开 `http://127.0.0.1:18641/`，点击「连接内核」并输入 `ZF_ADMIN_TOKEN`。可以在输入框下方切换已配置的提供商，或为后续消息指定模型 ID。健康检查命令如下。

```powershell
curl http://127.0.0.1:18641/health
```

跑一个任务：

```powershell
cargo run -p zf-cli -- run --message "列出当前目录并总结项目结构"
```

非 UI 服务可以直接走 CLI：

```powershell
cargo run -p zf-cli -- services jobs add nightly --interval 3600
cargo run -p zf-cli -- services memory add "Rust 内核使用 SQLite 持久化事件" --tags rust,kernel
cargo run -p zf-cli -- services memory search Rust
cargo run -p zf-cli -- services apps maze --width 15 --height 15
cargo run -p zf-cli -- services system backup . backups\kernel.tar.gz
cargo run -p zf-cli -- services automation windows
```

## 配置

复制 `config.example.toml` 为 `config.toml`。密钥只通过环境变量引用，不写进 TOML、数据库、日志或 API 返回值。

默认策略是只读工作区。需要写文件或执行命令时：

```toml
[policy]
allow_write = true
allow_shell = true
```

即使开启，`fs.write` 和 `process.exec` 仍然每次都需要审批。审批通过 JSON-RPC 的 `approval.resolve` 完成。

## JSON-RPC

端点：`POST /rpc`。配置了 `ZF_ADMIN_TOKEN` 时使用：

```http
Authorization: Bearer <token>
Content-Type: application/json
```

创建会话：

```json
{"jsonrpc":"2.0","id":1,"method":"session.create","params":{"title":"新任务","metadata":{"source":"ui"}}}
```

启动运行：

```json
{"jsonrpc":"2.0","id":2,"method":"run.start","params":{"session_id":"...","input":"完成任务","options":{"provider_id":"openai-main"}}}
```

读取事件：

```json
{"jsonrpc":"2.0","id":3,"method":"run.events","params":{"id":"run-id","after":0,"limit":500}}
```

完整方法列表和事件格式见 [UI_CONTRACT.md](docs/UI_CONTRACT.md)。

## 验证

```powershell
cargo fmt --all --check
cargo check --workspace --all-targets
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
```

## 边界

工作台覆盖对话与运行。任务调度、记忆及其他领域服务的入口见 [SERVICES.md](docs/SERVICES.md)。Python 专属的 DCC 桥、浏览器登录助手、QQ/微信适配和会员系统通过显式适配层接入。

当前版本不自动续跑崩溃前任务；重启时会把未完成运行标记为失败并关闭待审批项，避免状态永久卡住。

架构见 [ARCHITECTURE.md](docs/ARCHITECTURE.md)，旧模块映射见 [MIGRATION.md](docs/MIGRATION.md)。

