# 非 UI 服务

所有能力都在 `zf services` 下，也可以直接作为 Rust 库调用。

## 任务与记忆

```powershell
zf services jobs add nightly --interval 3600 --max-attempts 3
zf services jobs list
zf services memory add "Rust 内核使用 SQLite" --tags rust,kernel
zf services memory search Rust
```

## 系统

```powershell
zf services system backup . backups\kernel.tar.gz
zf services system restore backups\kernel.tar.gz restored
zf services system trash-list
zf services system audit-verify
$env:ZF_RELEASE_SEED = "long-random-secret"
zf services system sign target\debug\zf.exe
zf services system verify target\debug\zf.exe <public-key> <signature>
```

## 应用逻辑

```powershell
zf services apps maze --width 15 --height 15
zf services apps gomoku
zf services apps town-tick
```

## Windows 自动化

```powershell
zf services automation windows
zf services automation screenshot data\screen.png
zf services automation clipboard-get
zf services automation clipboard-set "hello"
zf services automation press ctrl+shift+s
```

## 媒体与浏览器

```powershell
zf services media probe video.mp4
zf services media resize input.png output.png 1280 720
zf services media download https://example.test/file.bin downloads file.bin
zf services browser profile --name work
zf services browser eval --url ws://127.0.0.1:9222/devtools/browser "1+1"
```

## 插件

```powershell
zf services plugins list --root plugins --state data\plugins.json
zf services plugins enable tool.file-tools --root plugins --state data\plugins.json
```

## 适配边界

- `zf-gateway` 提供 Telegram、Webhook、外部路由和 MCP 库接口。
- `zf-plugins::PythonAdapter` 是显式进程桥，不直接执行 Python 导入。
- DCC、QQ/微信、会员系统仍未迁移，需独立适配器。

