# Tray Agent

一款常驻系统托盘的极简 AI 助理，主打“随手召唤，即用即走”。它的一个核心目的，是把 AI 变成随时可叫出来的小代理，用来完成一些临时性的小任务，比如翻译、润色、改写、总结、代码片段解释等。

![Tray Agent logo](assets/logo.png)

> 状态：早期开发中（WIP）。当前以 Linux 为主，Windows/macOS 仍在适配路线中。

## 特性

- 随叫随用：全局快捷键或托盘点击一键呼出/隐藏窗口。
- 极简交互：一个输入框 + 对话列表，Enter 发送，Shift+Enter 换行。
- 会话即用即销毁：窗口失焦或关闭时自动清空对话，不做本地持久化，避免“上一次任务”污染下一次临时请求。
- Provider 可配置：
  - `openai`：兼容 OpenAI Chat Completions 接口的服务（只要支持 `POST /chat/completions` + `stream: true`）。
  - `anthropic`：兼容 Anthropic Messages 流式接口（`POST /messages` + `stream: true`）。
- 流式输出：后端通过 SSE/streaming 增量推送，前端打字机式展示。

## 运行方式

1. 启动后默认隐藏在托盘。
2. 通过托盘图标点击，或全局快捷键呼出窗口。
3. 托盘菜单提供 `Show` / `Settings` / `Quit`。
4. 输入任务（例如“把下面这段翻译成英文：...”）并发送。
5. 切换焦点/关闭窗口会自动清空对话，下一次唤起即是新会话。

提示：当你打开 Settings 页面时，应用会暂时关闭“自动隐藏并清理会话”的行为，便于编辑配置。

## 快速开始（开发）

### 前置依赖

- Node.js + `pnpm`
- Rust toolchain
- Tauri v2 运行/构建依赖（不同系统不同，建议按 Tauri 官方文档安装系统依赖）

### 本地开发

```bash
pnpm install
pnpm tauri dev
```

### 打包构建

```bash
pnpm tauri build
```

当前 `src-tauri/tauri.conf.json` 配置的 bundle 目标为 `deb` / `rpm`。构建产物通常在 `src-tauri/target/release/bundle/` 下。

## 配置

Tray Agent 会在首次启动时自动创建配置文件：

- `~/.config/tray-agent/config.json`

如果你使用过旧版本的单一 `provider` 配置结构，Tray Agent 会在启动时自动迁移为新的 `providers/default_provider` 结构并写回配置文件。

### 配置结构（当前版本）

```json
{
  "providers": {
    "default": {
      "kind": "openai",
      "base_url": "https://api.openai.com/v1",
      "api_key": "sk-...",
      "model": "gpt-4-turbo",
      "max_tokens": null
    }
  },
  "default_provider": "default",
  "settings": {
    "hotkey": "Win+Alt+E",
    "theme": "system"
  }
}
```

### Provider 说明

- `kind: "openai"`
  - `base_url` 需要提供 OpenAI Chat Completions 兼容接口：`{base_url}/chat/completions`
  - 使用 `Authorization: Bearer <api_key>` 鉴权
- `kind: "anthropic"`
  - `base_url` 需要提供 Anthropic Messages 接口：`{base_url}/messages`
  - 使用 `x-api-key: <api_key>` 鉴权
  - 可选 `max_tokens`（未配置时默认 1024）

### 快捷键格式

`settings.hotkey` 使用类似 `Ctrl+Alt+E`、`Win+Alt+E` 的格式（大小写不敏感，分隔符为 `+`）。

- Windows/Linux 常用：`Ctrl` / `Alt` / `Shift` / `Win`(或 `Super`/`Meta`)
- macOS 常用：`Command`(或 `Cmd`) / `Option` / `Shift` / `Ctrl`

## 隐私与数据

- 对话内容不落盘：只保存在内存中；窗口失焦/关闭会清空会话。
- 配置文件会落盘：包含 `api_key`，请注意本机用户权限与文件权限管理。

## 常见问题（FAQ）

### 1) Wayland 下快捷键不生效

Linux Wayland 环境下，全局快捷键通常需要桌面门户（XDG Desktop Portal）支持。Tray Agent 在 Wayland 下会尝试通过 portal 注册快捷键；如果失败：

- 检查桌面环境是否支持全局快捷键 portal（不同发行版/桌面环境差异较大）
- 尝试切换到 X11 会话验证
- 观察应用日志/错误提示（例如 `hotkey-error` 事件）

### 2) 托盘图标不显示

不同 Linux 桌面环境对系统托盘（Status Notifier / AppIndicator）的支持不一致。若托盘不可用，可先用全局快捷键呼出窗口排查。

### 3) API 请求失败或无流式输出

- 确认 `base_url` 是否真的提供对应路径（`/chat/completions` 或 `/messages`）
- 确认模型名与鉴权方式是否匹配
- 某些“OpenAI 兼容”服务的路径或流式行为可能存在差异，需要做适配

## 技术栈

- Tauri v2
- Rust（托盘、窗口事件、配置、网络请求、流式解析）
- React + Vite（极简 UI、事件监听、增量渲染）

## 路线图（Roadmap）

- 更像 Spotlight/Raycast 的 UI（更强的键盘交互与动画）
- Markdown 渲染（代码高亮、数学公式等）
- 更完善的 Provider 适配（更多 OpenAI 兼容差异处理、更多原生协议）
- Linux：更稳健的托盘与 Wayland 体验
- 分发：AppImage / Windows / macOS 打包与 CI

## 贡献指南

欢迎提交 Issue / PR（尤其是不同桌面环境下的托盘与快捷键兼容性问题）。

建议：

- Rust：保持改动小而清晰，优先写出可复用的适配层
- 前端：保持 UI 简洁，避免引入重依赖；优先增强键盘操作与可读性

## License

目前仓库未包含明确的许可证文件（License）。如果你计划公开发布或接受外部贡献，建议尽快补充 `LICENSE`。
