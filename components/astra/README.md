# AstraAgent 组件拆分

这里存放拆出的组件，供朱峰 Rust 桌面工作台或其他宿主单独接入。源项目对应 AstraAgent `c74966f83ed35275aace67c11abc48fbaea52b32`。独立算法和组件分别来自 AutoModelRouter `9ba754d02e08bc1069b0f629e2cbcd5981100500` 与 AstraIUI `79fd9e646120f9a5081441200c1d22901145b26f`，保留各自许可证。

| 组件 | 入口 | 宿主约定 |
|---|---|---|
| EXE 启动器 | [launcher](launcher/) | `build.cmd` 重建 GUI 和 CLI 两个 EXE。运行时在 EXE 同目录查找 `desktop.py` / `cli.py`，优先包内 Python 3.14，否则查找系统安装。启动器、桌面宿主是两个层 |
| 启动动画 | [startup](startup/) | `workspace-loading.html` 是 AstraAgent 当前首屏，`splash.html` 是小型启动窗。保留 SVG、CSS、JS。纯浏览器可预览，窗口操作和重试通过宿主桥调用 |
| 模型配置器 | [model-configurator](model-configurator/) | 原始源码位于 `upstream/`，独立界面位于 `index.html`。支持多服务商、模型显示名、模型 ID、默认模型、上下文、能力和价格，导出 Rust TOML 或路由目录 JSON |
| AutoRouter | [auto-router](auto-router/) | 使用 `auto_model_router.route()` 或 CLI。独立版按规则离线选择，源程序的 AI 判断与模型调用适配见 `upstream/` |
| IUI | [iui](iui/) | `IuiStore` 提供结构校验、会话约束和修订冲突检查，`iui.mjs` 渲染组件。宿主管理会话权限、表单提交和需要人工确认的操作 |

## 预览启动动画和配置器

在本目录启动 Python 静态服务：`python -m http.server 8769 --bind 127.0.0.1`。打开下列表面。

- `http://127.0.0.1:8769/startup/workspace-loading.html`
- `http://127.0.0.1:8769/startup/splash.html`
- `http://127.0.0.1:8769/model-configurator/`
- `http://127.0.0.1:8769/iui/examples/browser.html`

主启动动画提供 `setWorkspaceLoading(phase, message)` 和 `configureWorkspaceLoading(labels)`。布置到 WebView 时，由宿主报告准备、失败等阶段。最小化、最大化、关闭和拖动由 `workspace-native.js` 中的宿主调用处理。

## 配置器与路由

配置器使用当前 WebView 或浏览器的本地配置，字段里只接受密钥环境变量名。模型列表可手动编辑，也可从 JSON 数组或接口的 `data` 数组导入。在朱峰中使用导出的 `[[providers]]` 块时，替换配置中的旧提供商块，再重开工作台。Rust 导出支持 Chat Completions 和 Messages，拒绝将 Responses 或非对话默认模型转成聊天配置。目录中的上游源码保留 AstraAgent 原本的在线“获取模型”和模型规格匹配入口。

将配置器导出的路由 JSON 传给独立路由器。

```powershell
$env:PYTHONPATH = (Resolve-Path .\auto-router\src).Path
python -m auto_model_router .\router-models.json "整理项目笔记" --minimum-tier standard
```

IUI 的 `mount`、`get`、`update` 和 `answer` 接口说明见 [IUI README](iui/README.md)。确认卡回传用户选择，工具执行权限由宿主独立核验。

## 账号

两套源项目的登录边界、密钥存储和迁移顺序见 [账号连接核对](ACCOUNT_CONNECTIONS.md)。
