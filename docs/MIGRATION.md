# 旧内核迁移映射

## 保留并重写

| 旧实现 | 新实现 | 说明 |
|---|---|---|
| `kernel_core.EventBus` | `zf-kernel::EventBus` | Tokio broadcast，事件同时持久化 |
| `kernel_core.PluginStore` | SQLite sessions/runs/events 边界 | 新内核不加载 Python 插件 |
| `kernel_ctx` 能力面板 | Tool/Provider/UI 三层契约 | UI 不再拥有内核挂载权 |
| `kernel_mgr` 插件热插拔 | 暂不迁移 | Python 动态插件不属于 Rust 内核 |
| `agent_loop.py` / `loop_s.py` | `zf-kernel::runtime` | 精简为单一 ReAct 循环 |
| `model_config.py` | `Config` + `ProviderRegistry` | 密钥改为环境变量引用 |
| `syscall.py` | 工具策略 + 审批 + audit | 默认拒绝危险操作 |
| `tool_base.py` | `zf-tools` | 工作区路径与工具 schema 统一 |
| OpenAI/Anthropic adapter | `zf-providers` | 两套协议统一为 CompletionRequest/Response |
| SSE/前端事件消费 | SQLite 事件游标 | UI 可轮询，也可后续加 SSE |
| `employee_scheduler` / `watchdog` / `supervisor` | `zf-jobs` | 持久任务、重试、cron、健康检查 |
| `memory_*` / `rag_*` / `vector_memory` | `zf-knowledge` | FTS、向量、文档切分与 RAG |
| `browser_plugin` / `browser_engine` | `zf-browser` | CDP 与资料目录；登录助手仍为适配层 |
| `sys_input` / `sys_hotkey` / `screenshot_capture` | `zf-automation` | Windows API 重写 |
| `tts_*` / `ivideo_stream` / `comics_download` | `zf-media` | Provider、下载、图片与 ffmpeg 管线 |
| `bot_gateway` / `external_*` / `zhufeng_mcp_server` | `zf-gateway` | Telegram、Webhook、路由与 MCP |
| `chess_engine` / `town_*` / `escape_solver` / `script_engine` | `zf-apps` | 纯逻辑 Rust 化 |
| `backup_version` / `trash` / `audit_chain` / `vault` / `updater` | `zf-system` | 系统基础设施 Rust 化 |
| `kernel_mgr` / `plugins/` manifest | `zf-plugins` | manifest、能力、状态与进程宿主 |

## 明确不迁移

- `public/` 全部前端资源。
- 桌面壳、托盘、无限画布、Dock、窗口管理。
- i 小说、i 视频、i 小镇、棋类、漫画等应用生态。
- 浏览器自动化、录屏、语音、快捷键、桌面输入。
- Python 专属 DCC 适配、浏览器登录助手、QQ/微信适配。
- 会员、计费和官方模型同步。

以上未迁移项应通过显式适配层或独立服务接入，不能重新堆进内核。

这些功能如果需要，应作为新 UI、新工具或独立服务重新设计，不能直接塞回内核。

## 数据

新内核使用独立 SQLite 数据库，不读取旧 `private/`。旧对话、密钥和个人数据不复制、不迁移。若未来需要迁移，应另写显式导入器，并经过用户确认。

