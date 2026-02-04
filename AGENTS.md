# Tray Agent

## 1. 项目概述
Tray Agent 是一款常驻系统托盘的极简 AI 助理，旨在提供“即用即走”的高效对话体验。用户通过快捷键或托盘菜单快速唤起，在极简界面中完成 AI 交互，并在窗口隐藏时自动重置上下文。

## 2. 核心功能
- **极简交互**：界面类似于 Spotlight 或 Raycast，仅保留输入框与对话列表。
- **自动会话管理**：
    - **内存记忆**：会话期间支持多轮对话上下文。
    - **即时销毁**：窗口失焦或关闭时，自动清空会话记忆，不持久化存储，确保隐私与下次唤起的新鲜感。
- **Provider 兼容性**：核心兼容 OpenAI API 协议（支持 DeepSeek, Groq, Ollama 等）。

## 3. 技术方案 (Tauri v2)

### 3.1 技术栈
- **框架**: [Tauri v2](https://v2.tauri.app/)
- **后端**: Rust (处理系统集成、配置文件、API 请求)
- **前端**: React/Vue + Tailwind CSS (UI 渲染)
- **关键插件**:
    - `tauri-plugin-global-shortcut`: 全局热键。
    - `tauri-plugin-shell`: 外部链接打开。
    - `tauri-plugin-http`: 流式 API 请求。

### 3.2 跨平台实现路线

#### **Linux (KDE / GNOME)** - *首要目标*
- **托盘实现**: 依赖 `libayatana-appindicator` 实现 D-Bus 状态通知。
- **窗口管理**: 适配 X11/Wayland。解决 Wayland 下全局快捷键的权限问题。
- **界面属性**: 设置窗口类型为 `Utility` 或 `Toolbar`，确保不在任务栏显示，并实现失焦隐藏。

#### **Windows** - *次要目标*
- **托盘实现**: 使用 Windows 系统托盘标准 API。
- **环境要求**: 依赖 WebView2 运行时。
- **窗口管理**: 利用 `winapi` 或 `windows-rs` 确保窗口弹出时强制夺取焦点（Force Focus）。

#### **macOS** - *后续适配*
- **托盘实现**: 适配 macOS Menu Bar (NSStatusItem)。
- **应用类型**: 设置为 `LSUIElement` (Accessory App)，使其在 Dock 中不占位。
- **窗口位置**: 动态计算位置，确保在菜单栏图标下方弹出。

## 4. 配置文件
路径：`~/.config/tray-agent/config.json`
```json
{
  "provider": {
    "base_url": "https://api.openai.com/v1",
    "api_key": "sk-...",
    "model": "gpt-4-turbo"
  },
  "settings": {
    "hotkey": "Alt+Space",
    "theme": "system",
    "always_on_top": true
  }
}
```

## 5. 详细路线图 (Implementation Roadmap)

### 第一阶段：核心骨架 (Core Foundation)
- [x] **Tauri v2 环境搭建**: 初始化项目，配置跨平台权限。
- [x] **配置引擎**: 实现基于 Rust 的配置文件读取、验证与写入逻辑。
- [x] **托盘基础**: 实现跨平台托盘图标加载及基础菜单（显示、退出）。

### 第二阶段：系统集成 (System Integration)
- [ ] **Linux (KDE/GNOME)**:
    - 实现基于 `libayatana-appindicator` 的托盘逻辑。
    - 处理 Linux 下窗口的 `AlwaysOnTop` 与 `SkipTaskbar` 属性。
- [ ] **Windows**:
    - 适配 Windows 任务栏通知区域。
    - 解决窗口弹出时的层级与焦点争夺问题。
- [ ] **macOS**:
    - 配置 `Info.plist` 实现无 Dock 图标运行。
    - 适配 Menu Bar 点击触发逻辑。
- [x] **全局快捷键**: 集成 `tauri-plugin-global-shortcut`，支持动态从配置加载热键。

### 第三阶段：AI 逻辑与 UI (Feature & AI)
- [ ] **极简 UI 开发**:
    - 设计无边框、半透明（模糊背景）的输入框界面。
    - 实现 Markdown 消息渲染（代码高亮、数学公式）。
    - 支持自动聚焦逻辑：`window.on_show` -> `input.focus()`。
- [x] **OpenAI 适配**:
    - 后端封装流式请求逻辑（EventSource / Streaming）。
    - 实现前端打字机效果显示。
- [x] **内存会话控制**:
    - 监听 `tauri::WindowEvent::Focused(false)`。
    - 触发 `clear_messages` 信号，重置前端状态机。

### 第四阶段：分发与优化 (Distribution)
- [ ] **优化**:
    - 适配 Linux 环境下的窗口弹出动画。
    - 针对不同 DPI 缩放的 UI 适配。
- [ ] **打包**:
    - Linux: 提供 `.deb` 和 `AppImage`。
    - Windows: 提供 `.exe` 安装包。
    - macOS: 提供 `.dmg` 及签名指导。

## 6. 变更记录
- 2026-02-04：新增 Rust 配置引擎（`~/.config/tray-agent/config.json`），支持读取、校验与保存配置。
- 2026-02-04：实现系统托盘菜单与点击切换显示，窗口失焦自动隐藏并触发会话清理。
- 2026-02-04：实现 OpenAI 兼容流式请求（SSE）与前端增量渲染。
- 2026-02-04：前端更新为极简输入与对话列表界面，热键从配置动态注册。
- 2026-02-04：新增依赖 `tauri-plugin-global-shortcut`、`tauri-plugin-http`、`tauri-plugin-shell` 与 `reqwest` 等。
- 2026-02-04：UI 目前使用自定义 CSS 实现半透明效果，尚未接入 Tailwind。
- 2026-02-04：Linux 构建仅支持本地 `deb`/`rpm` 打包，Windows/macOS 需在对应系统或 CI 上构建。
