# 架构

## 分层

```text
zf-cli
  |
zf-kernel ----------------> JSON-RPC / HTTP
  |       |
  |       +--> zf-providers (OpenAI-compatible, Anthropic)
  |       +--> zf-tools    (registry, path policy, built-in tools)
  |       +--> zf-storage  (SQLite)
  |
zf-core (config, errors, messages, runs, events)

domain crates
  zf-jobs        persistent schedules, retries, health
  zf-knowledge   memory, FTS, vectors, RAG
  zf-browser     CDP client and profiles
  zf-automation  Windows desktop automation
  zf-media       download, image, ffmpeg, TTS
  zf-gateway     bots, webhooks, routing, MCP
  zf-apps        chess, town, contest, script, maze
  zf-system      backup, trash, audit, vault, signing, updater
  zf-plugins     manifests, capabilities, process host
```

依赖方向单向向下。`zf-core` 不知道 HTTP、SQLite 或具体模型；`zf-kernel` 负责编排，不实现具体工具和模型协议。

领域 crate 只依赖 `zf-core` 和自己的基础设施，不依赖 UI。CLI 是领域能力的第一个调用方，未来 UI 应复用同一套库接口或 JSON-RPC 包装。

## 运行模型

1. `run.start` 在 SQLite 创建 `queued` 运行并持久化 `run.created`。
2. Tokio 任务把运行切为 `running`，加载会话历史并进入 ReAct 循环。
3. 每轮调用 Provider，持久化助手消息和 `model.message` 事件。
4. 工具调用先过注册表和策略。读写路径必须留在工作区内，危险工具进入审批队列。
5. 工具结果持久化为 tool 消息，并写入审计记录。
6. 完成、失败、取消、超时都会落终态和终态事件。

事件按运行维护单调递增 `seq`。UI 断开不影响运行，重连后传 `after` 断点续读。

## 状态真源

- SQLite 是会话、运行、消息、事件、审批和审计的真源。
- 内存只保存活跃任务的取消令牌和 JoinHandle。
- Provider 密钥只从环境变量解析，运行时保存在 `SecretString` 中。
- 配置不保存密钥，Provider 列表 API 只返回环境变量名。

## 扩展点

- 新模型：实现 `zf_providers::Provider`，注册进 `ProviderRegistry`。
- 新工具：实现 `zf_tools::Tool`，注册进 `ToolRegistry`。
- 新 UI：只依赖 JSON-RPC 契约，不导入 Rust 内部类型。
- 新存储：当前 Storage 是具体实现；需要替换时保持 `Kernel` 面向存储接口 rather than SQL。

