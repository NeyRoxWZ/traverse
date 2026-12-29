<div align="center">
  <img src="assets/logo-color.png" width="100" alt="Traverse">
  <h1>Traverse</h1>
  <p>用一套鼠标和键盘，在 Mac 和 Windows 电脑之间自由操作，还能共享剪贴板。</p>
  <p><a href="https://github.com/NeyRoxWZ/traverse/releases/latest"><strong>下载</strong></a> · <a href="https://neyroxwz.github.io/traverse/">官网与在线演示</a> · <a href="https://github.com/NeyRoxWZ/traverse">源代码</a> · <a href="README.md">English</a> · <a href="README.fr.md">Français</a></p>
  <p>免费开源 · macOS 13+ 与 Windows 10 / 11 · GPL-3.0</p>
  <a href="https://neyroxwz.github.io/traverse/"><img src="assets/traverse.gif" width="920" alt="光标从 Windows 跨界到 macOS，再返回"></a>
</div>

## 为什么选择 Traverse？

你的桌上有 Windows PC 和 Mac，或者两台笔记本，甚至三台电脑。你希望**一套**鼠标和**一套**键盘就能操作所有电脑，在这台复制、到那台粘贴，不需要数据线、云账号或订阅。

Traverse 是一个小巧的原生应用（几 MB，空闲时 CPU 占用约 0%），只通过局域网就能做到这些。它与众不同的地方：

- **有意触发跨界。** 只有光标在屏幕边缘*推*一下，才会切换到另一台电脑，绝不会意外跳屏。短暂的屏幕弯曲动画会显示推力正在积累。
- **游戏感知。** 游戏或视频全屏时、应用隐藏或锁定光标时、排除列表中的应用位于前台时，都不会切换。
- **Mac ↔ Windows 顺畅协作。** 按键按物理位置发送，所以 AZERTY、QWERTZ 和 QWERTY 布局都能直接用。Ctrl ↔ Cmd 会自动对调，常用快捷键也会翻译（Alt+Tab → Cmd+Tab、Alt+F4 → Cmd+Q、Win+Shift+S → Cmd+Shift+4……）。
- **隐私优先。** 所有数据都留在你的局域网内，端到端加密。无需账号、无需服务器、无遥测。

<a id="features"></a>

## 功能

| | |
|---|---|
| **共享鼠标与键盘** | 最多支持 **4 台电脑**，屏幕每侧一台，任意组合：Windows ⇄ Mac、Windows ⇄ Windows、Mac ⇄ Mac。 |
| **共享剪贴板** | 文本、图片（包括截图）、文件和整个文件夹。这里复制，那里粘贴。 |
| **拖拽文件** | 把文件拖到屏幕边缘，它就会出现在另一台电脑你指定的文件夹里。 |
| **发送文件（类似 LocalSend）** | 从菜单栏/托盘图标选择*发送文件…*，或在 Windows 资源管理器中右键 › *发送到 › Traverse*。任意文件、任意名称、任意大小，可一次发送多个。 |
| **拖拽链接** | 把链接（或地址栏里的锁形图标）拖到另一侧：它会在另一台电脑的浏览器中打开。 |
| ⌨**快捷键翻译** | Windows 和 Mac 的快捷键在另一系统上完成同样的操作，并适配你的键盘布局。 |
| **锁屏与睡眠同步** | 锁定或让一台电脑睡眠，其他电脑会跟着执行。因闲置自动触发的锁屏不会转发。 |
| ⏸**一键暂停** | 从菜单栏/托盘图标暂停全部功能，并在所有电脑上同步。 |
| **状态一目了然** | 图标上的绿点表示你正在控制另一台电脑，橙点表示这台电脑正被控制。 |
| **一键配对** | 局域网中的电脑会自动出现：点击**连接**，在另一台上接受即可。不用输入代码。 |
| **紧急键** | Ctrl+Alt+Esc（可自定义）让每台电脑立刻拿回自己的鼠标。 |
| **8 种语言** | English、Français、Español、Deutsch、Português、Italiano、简体中文、繁體中文。跟随系统语言。 |
| **永不休眠** | 可选让电脑保持唤醒且屏幕常亮。被控制的电脑在使用期间不会睡眠。 |
| **自动更新** | SHA-256 校验，而且在你控制其他电脑时绝不应用更新。 |

每个功能在设置里都有独立开关。

## 工作原理

```mermaid
flowchart LR
    subgraph PC["Windows PC (keyboard + mouse)"]
        H[Low-level hooks<br/>raw mouse input] --> E1[Engine<br/>edge push detection]
    end
    subgraph Mac["Mac"]
        E2[Engine] --> I[CGEventPost<br/>injects mouse & keys]
    end
    E1 -- "UDP · ChaCha20-Poly1305<br/>mouse, keys, control" --> E2
    E1 -- "TCP · ChaCha20-Poly1305<br/>clipboard, files" --> E2
    E1 <-. "UDP broadcast<br/>discovery (port 24842)" .-> E2
```

1. 每台电脑每秒在局域网中广播一次自己的存在。
2. 当你把光标推向某个边缘，而该侧有已配对的电脑时，本地电脑会**捕获**鼠标和键盘（此时光标会隐藏），并把每次移动和按键封装成小型加密 UDP 包转发出去。
3. 另一台电脑会把这些输入**注入**系统，就像来自它自己的设备。向相反方向的边缘推动，就会把控制权交还回去。
4. 剪贴板内容和文件通过另一条加密 TCP 连接传输，所以 2 GB 的文件夹也不会拖慢鼠标。

完整技术说明见 [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md) 和 [docs/PROTOCOL.md](docs/PROTOCOL.md)。

<a id="install"></a>

## 安装

从 **[Releases](https://github.com/NeyRoxWZ/traverse/releases/latest)** 下载最新版本：

| 系统 | 文件 | 安装方式 |
|---|---|---|
| **Windows 10 / 11** | `Traverse-windows-x64.exe` | 运行即可。Traverse 会自动安装（开始菜单、桌面快捷方式、带卸载入口的“已安装的应用”条目），并随 Windows 启动。 |
| **macOS 13+**（Apple Silicon 与 Intel） | `Traverse-macos.dmg` | 打开后把 **Traverse** 拖进**应用程序**。 |

首次启动时，简短的**设置助手**会引导你：

1. **语言**
2. **权限**（仅 Mac）：移动鼠标和输入文字需要*辅助功能*权限。*屏幕录制*权限是可选的，仅用于边缘动画。
3. **找到你的另一台电脑**：点击**连接**，然后在另一台电脑上接受。
4. **它在哪里？** 点击屏幕中它所在的那一侧。

就这样。在每台电脑上安装 Traverse，并确保都在同一个 Wi-Fi 或路由器下。**所有电脑必须运行相同版本的 Traverse**：如果有一台版本落后，Traverse 会提示该更新哪一台。

### Homebrew（macOS）

项目的 Homebrew tap 可安装 macOS 应用。

```bash
brew tap neyroxwz/traverse https://github.com/NeyRoxWZ/traverse
brew install --cask neyroxwz/traverse/traverse
```

## 对比

| | Traverse | Synergy | Barrier / Input Leap | Mouse Without Borders | ShareMouse |
|---|:-:|:-:|:-:|:-:|:-:|
| 免费开源 | ✓ | —（付费） | ✓ | ✓（仅 Windows） | —（付费） |
| Mac ↔ Windows | ✓ | ✓ | ✓ | — | ✓ |
| Windows ↔ Windows、Mac ↔ Mac | ✓ | ✓ | ✓ | 仅 Windows | ✓ |
| 无需服务端/客户端配置 | ✓ | — | — | ✓ | ✓ |
| 一键配对 | ✓ | — | — | 需输入代码 | ✓ |
| 有意（推动）跨界 | ✓ | — | — | — | — |
| 游戏/全屏感知 | ✓ | 部分 | 部分 | — | 部分 |
| 快捷键翻译 | ✓ | — | — | — | 部分 |
| 剪贴板：图片与文件 | ✓ | ✓ | 仅文本 | ✓ | ✓ |
| 端到端加密 | ✓ | ✓ | TLS | ✓ | ✓ |

*以上对比基于我们对各项目的理解；欢迎指正。*

## 常见问题

**真的免费吗？** 是的。基于 GPL-3.0 免费开源。无账号、无云服务、无遥测。

**能通过互联网使用吗？** 不能，仅限局域网（同一个 Wi-Fi 或路由器）。这样既快（约 1 ms）又私密。

**能配合游戏使用吗？** 可以。当全屏应用位于前台，或游戏隐藏/锁定光标时，Traverse 绝不会切换电脑。如果游戏在窗口中保持显示光标，请把它加入*设置 › 切换 › 排除的应用*。

**电脑之间互相看不到。** 确认它们在同一网络，并且防火墙允许 Traverse 通过（Windows 首次启动时会询问）。你也可以在*设置 › 设备*中手动填写另一台电脑的 IP 地址。

**macOS 在更新后又要求授权。** 打开*系统设置 › 隐私与安全性 › 辅助功能*，用 **−** 移除 Traverse，再用 **+** 重新添加。

**我的数据安全吗？** 输入和剪贴板数据永远不会离开你的局域网，所有内容都用只有已配对电脑知道的密钥加密。详见 [SECURITY.md](SECURITY.md)。

**支持 Linux 吗？** 暂时不支持：我们只发布能在真实机器上测试的版本。

## 从源码构建

环境要求：[Rust](https://rustup.rs)（稳定版）。macOS 上还需要 Xcode **命令行工具**（`xcode-select --install`）。

```bash
git clone https://github.com/NeyRoxWZ/traverse.git
cd traverse
cargo test
cargo build --release            # Windows：target/release/traverse.exe
./scripts/build-mac.sh           # macOS：在 dist/ 生成通用 Traverse.app + .dmg
```

项目结构、翻译和发布流程见 [CONTRIBUTING.md](CONTRIBUTING.md)。

## 项目状态

Traverse 还很年轻，迭代很快。变更记录见 [CHANGELOG.md](CHANGELOG.md)。欢迎在 [Issues](https://github.com/NeyRoxWZ/traverse/issues) 提交问题反馈和想法。

## 其他项目

[MacTendly](https://github.com/NeyRoxWZ/MacTendly) · [FolderHop](https://github.com/NeyRoxWZ/FolderHop)

## 许可证

[GPL-3.0](LICENSE) © NeyRox。你可以使用、研究、修改和分享 Traverse。你分发的版本必须继续以相同许可证开源。

<sub>关键词：在 Mac 与 Windows 之间共享鼠标键盘、软件 KVM 切换器、Synergy 替代、Barrier 替代、Input Leap 替代、Mouse Without Borders for Mac、ShareMouse 替代、Mac Windows 共享剪贴板、多电脑鼠标、跨平台 KVM、Rust。</sub>
