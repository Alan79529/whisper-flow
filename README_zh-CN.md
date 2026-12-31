<div align="center">

<img src="docs/assets/whisperflow-hero.jpg" alt="WhisperFlow — 自然开口，随处落字，100% 本地。" width="100%" />

# WhisperFlow

**面向 Windows 的 Apple HIG「灵动岛」本地语音听写伴侣。**

*在 Windows 任意应用中按下全局快捷键，自然地说中文、英文或中英混说技术术语，WhisperFlow 在本机 GPU 毫秒级完成转写并精准粘贴到当前光标处 — 全程不弹笨重大窗口、不抢输入焦点、不向云端上传一帧音频。*

[![CI](https://img.shields.io/github/actions/workflow/status/Alan79529/whisper-flow/ci.yml?branch=main&style=flat-square&label=CI)](https://github.com/Alan79529/whisper-flow/actions/workflows/ci.yml)
[![Release](https://img.shields.io/github/v/release/Alan79529/whisper-flow?style=flat-square&label=Release&color=0a84ff)](https://github.com/Alan79529/whisper-flow/releases/latest)
[![Scoop](https://img.shields.io/badge/Scoop-whisper--flow-38bdf8?style=flat-square)](https://github.com/Alan79529/whisper-flow/blob/main/bucket/whisper-flow.json)
[![License: MIT](https://img.shields.io/badge/license-MIT-34c759?style=flat-square)](LICENSE)
[![Rust](https://img.shields.io/badge/Rust-%23!%5Bforbid(unsafe__code)%5D-1d1d1f?style=flat-square&logo=rust&logoColor=white)](src-tauri/src/lib.rs)
[![Tauri 2](https://img.shields.io/badge/Tauri%202-React%2019-0a84ff?style=flat-square&logo=tauri&logoColor=white)](src-tauri/tauri.conf.json)
[![Models](https://img.shields.io/badge/whisper--cs--asr-v6%20Pro%20%C2%B7%20v5%20Fast-7c3aed?style=flat-square)](https://huggingface.co/xiaoli1234/whisper-cs-asr)
[![Term Recall](https://img.shields.io/badge/%E6%8A%80%E6%9C%AF%E6%9C%AF%E8%AF%AD%E5%8F%AC%E5%9B%9E-95.29%25%20%C2%B7%200%25%20%E5%B9%BB%E8%A7%89-0d9488?style=flat-square)](#官方双旗舰本地模型)
[![Privacy](https://img.shields.io/badge/%E4%BA%91%E7%AB%AF%20API%20Key-%E9%9B%B6%E9%9C%80%E6%B1%82-10b981?style=flat-square)](#系统架构)
[![Kora](https://img.shields.io/badge/Kora%20%E7%94%9F%E6%80%81-%E5%85%B1%E4%BA%AB%20%3A18000%20%E6%98%BE%E5%AD%98-f59e0b?style=flat-square)](https://github.com/Alan79529/kora)

[English](README.md) · **简体中文** · [下载 v0.2.0](https://github.com/Alan79529/whisper-flow/releases/tag/v0.2.0) · [官方模型库 (HF)](https://huggingface.co/xiaoli1234/whisper-cs-asr) · [系统架构](#系统架构) · [Kora 知识库生态](https://github.com/Alan79529/kora) · [Agent 语音技能](skills/whisper-flow/SKILL.md)

</div>

---

## 为什么做 WhisperFlow？

市面上的桌面语音工具往往在两难之间妥协：云端输入法要把私密工作语音上传远端，且对中英混说专业术语识别稀碎；而传统本地套壳工具一启动就弹出 `920×660` 的笨重大窗，还频繁抢走编辑器焦点导致粘贴失效。

**WhisperFlow 像一块原生的 Apple 配件，为 Windows 深度创作者与工程师量身打造：**

- **唯一主界面 = Apple HIG 4 态灵动岛**：彻底去掉启动大窗口。平时仅以深色黑曜石磨砂 **`156×36 px`** 胶囊安静常驻屏幕顶部/底部居中（拖拽超过 6px 自动吸附并记忆停靠位）；按下 `Alt+Space` 丝滑形变为 **`320×56 px`** 实时波形条，转写粘贴后轻提示 **`✓ 已粘贴`** + 首句摘要并在 1.5s 优雅收回；点击胶囊展开 **`380×440 px`** 抽屉面板，点击岛外或按 `Esc` 立即收起。
- **工程级零抢焦点与零透明遮罩误拦截**：静默 / 录音 / 轻提示 3 态全程保持 `WS_EX_NOACTIVATE`（`focusable: false`）+ 紧贴物理窗体尺寸（`180×56` / `344×76`），所有窗口变更经无锁 `run_on_main_thread` 串行派发。无论光标在 VS Code、Cursor、Word、Notion 还是微信，自动粘贴 100% 精准落位并自动恢复原剪贴板。
- **双旗舰本地 GPU 模型与单卡无峰值原位热切**：直连 [`xiaoli1234/whisper-cs-asr`](https://huggingface.co/xiaoli1234/whisper-cs-asr) 官方双旗舰（`v6 Pro` 32 层高精度 + `v5 Fast` 4 层极速版，CTranslate2 `int8_float16`）。启动自动探测 GPU 显存推荐档位，支持 `hf-mirror.com` 国内镜像断点续传 + SHA256 校验，并通过 `POST /v1/models/switch` 先释旧显存再载新权重 — 8 GB 显卡切换绝不显存翻倍。
- **场景感知热词、4 秒声纹过滤与 M4 个人纠错飞轮**：自动识别前台应用，在 IDE/终端按 `<= 220` token 预算注入 Kora 与个人热词，在微信/QQ 等聊天场景自动关闭技术词表防过偏；支持 **4 秒快录 CAM++ 声纹**（`0.00%` EER）过滤旁人声音；历史记录内联纠错自动打包 `(音频, 原文, 纠错文本)` 回流 M4 飞轮。

---

## 界面一览

<p align="center">
  <img src="docs/assets/preview-island-4states.png" alt="WhisperFlow Apple HIG 4 态灵动岛 — 静默胶囊、实时波形录音、已粘贴轻提示与抽拉展开面板" width="100%" />
</p>
<p align="center">
  <sub><b>Apple HIG 4 态灵动岛形变</b> — 静默态 <code>156×36</code> 安静常驻，按下快捷键横向展开为 <code>320×56</code> 16 kHz 实时波形与声纹过滤提示，完成后短暂弹出 <code>✓ 已粘贴</code> 摘要并 1.5s 收回，点击即可向下/向上平滑展开 <code>380×440</code> 三段式面板。</sub>
</p>

<table>
  <tr>
    <td width="50%">
      <img src="docs/assets/preview-editor-overlay.png" alt="不抢焦点的编辑器悬浮听写" width="100%" />
      <p align="center"><sub><b>零抢焦点悬浮听写</b> — <code>WS_EX_NOACTIVATE</code> 浮于代码编辑器顶部，按前台应用自动注入技术词表，说完直接落字到光标处并恢复原剪贴板。</sub></p>
    </td>
    <td width="50%">
      <img src="docs/assets/preview-drawer-voice.png" alt="双旗舰模型原位热切与 4 秒声纹快录" width="100%" />
      <p align="center"><sub><b>双旗舰热切 &amp; 4 秒快速录声纹</b> — 界面仅保留 <code>v6 Pro</code> / <code>v5 Fast</code> 双旗舰（零实验杂项），支持 4 秒 CAM++ 声纹录入、频谱降噪与 <code>:18000</code> 共享状态监控。</sub></p>
    </td>
  </tr>
  <tr>
    <td width="50%">
      <img src="docs/assets/preview-drawer-history.png" alt="紧凑历史记录、一键重贴与 M4 纠错回流" width="100%" />
      <p align="center"><sub><b>紧凑历史、一键重贴与 M4 纠错</b> — 单行预览 + 点击展开全文 + 一键复制 / 收起归还焦点重贴，内联纠错连同 30 条滚动本地 WAV 缓存一键回流 M4。</sub></p>
    </td>
    <td width="50%">
      <img src="docs/assets/preview-drawer-settings.png" alt="快捷键、顶部底部停靠与折叠高级设置" width="100%" />
      <p align="center"><sub><b>克制的折叠式设置</b> — 快捷键预设、按一下切换/长按说话、顶部/底部居中停靠切换、自动粘贴与剪贴板恢复；Kora 同步、国内镜像与本地目录整齐折叠收纳。</sub></p>
    </td>
  </tr>
</table>

---

## 系统架构

<p align="center">
  <img src="docs/assets/whisperflow-architecture.png" alt="WhisperFlow v0.2 系统架构图 — 单窗口灵动岛、零 Unsafe Rust 内核、whisper-cs-asr v6.0 本地 GPU 引擎、M4 飞轮与 Kora 共生生态" width="100%" />
</p>

WhisperFlow 将原生桌面交互与本地 GPU 推理清晰解耦为四层（`#![forbid(unsafe_code)]` Rust + Tauri 2 + React 19 + 本地 HTTP）：

1. **单窗口灵动岛外壳（`Tauri 2 + React 19`）** — 唯一无边框透明置顶 `island` 窗口，严格紧贴 4 态物理边界（`180×56` / `344×76` / `404×468`），配合 Apple 弹簧曲线（`cubic-bezier(0.32, 0.72, 0, 1)`）、260ms 防抖拖拽吸附与 `Esc`/失焦自动归还焦点。
2. **零 Unsafe 原生 Rust 内核（`src-tauri/src/`）** — `audio.rs`（cpal 16 kHz 抗混叠重采样 + 实时 RMS 波形）、`paste.rs`（文本/图片剪贴板备份 + RAII `Ctrl+V` 守卫 + 恢复）、`context.rs`（前台应用分类 + `<= 220` token 预算器）、`models.rs`（显存探测 + `hf-mirror.com` 断点续传与 SHA256 校验）、`engine.rs`（`.no_proxy()` 本地回环客户端与托管/共享进程管理）。
3. **本地 GPU 语音引擎（`whisper-cs-asr v6.0` · `:18000`）** — CTranslate2 `int8_float16` 双旗舰推理、`_GpuGate` 原位显存安全切换、CPU CAM++ ONNX 声纹门控与 Step A 零幻觉拼写纠偏。
4. **M4 个人飞轮 &amp; 可选 Kora 共生（`:7788` ↔ `:18000`）** — 有界 30 条本地 16 kHz WAV 缓存支持音频+文本回流，与 [Kora](https://github.com/Alan79529/kora) 共享同一份 GPU 显存并实时拉取领域词表。

---

## 官方双旗舰本地模型

公开托管于 [`xiaoli1234/whisper-cs-asr`](https://huggingface.co/xiaoli1234/whisper-cs-asr)（`manifest.json`，CTranslate2 `int8_float16`），支持国内 `hf-mirror.com` 自动回退与 SHA256 完整性校验。以下数据均为本机 **RTX 4060** 同卡实测：

| 旗舰档位 | 模型架构 | 磁盘 / 显存 | 推理延迟 | 专业域 `PD` MER ↓ | 术语召回 ↑ | 真实 `.m4a` MER ↓ | 幻觉率 ↓ | 适用场景 |
| :--- | :---: | :---: | :---: | :---: | :---: | :---: | :---: | :--- |
| **`v6 Pro`** *(`v6-large-v3-pro`，默认)* | 32 层 Large-v3（`GRPO + Step A`） | ~1.48 GB / **~2.0 GB** | ~1.0 s | **8.06%** | **95.29%** | 8.74% | **0.00%** | 8 GB+ 显卡主力，最强中英语义与抗噪表现 |
| **`v5 Fast`** *(`v5-turbo-fast`)* | 4 层 Turbo（`SFT + Step A`） | ~781 MB / **~1.4 GB** | **~0.45 s** | 9.13% | 92.94% | **7.86%** | **0.00%** | 4–6 GB 显卡与高频极速输入 |

同时支持 **3 种无锁定接入方式**：官方模型库一键下载与原位热切、指定任意本地 CT2 模型目录、或连接已有外部 OpenAI 兼容 `/v1/audio/transcriptions` 服务。

---

## 对比同类方案

| 核心能力 | **WhisperFlow v0.2** | Superwhisper | Windows 语音输入 (`Win+H`) | 云端语音听写工具 |
| :--- | :---: | :---: | :---: | :---: |
| Windows 10/11 原生 Apple HIG 灵动岛 | **支持（4 态形变）** | 仅 macOS / iOS | 旧式悬浮条 | 笨重主窗口 |
| 100% 本机 GPU 离线，音频零上传 | **支持** | 部分 | 需联网 | 仅云端 |
| 严守不抢输入焦点（`WS_EX_NOACTIVATE`） | **支持** | 支持（macOS） | 部分 | 经常丢焦点 |
| 中英混说与工程术语识别精度 | **95.29% 术语召回** | 通用 Whisper | 中英混说较弱 | 参差不齐 |
| 双旗舰单卡原位热切（零显存翻倍） | **支持（`v6 ↔ v5`）** | 需重载 | 不支持 | 不适用 |
| 4 秒 CAM++ 声纹过滤旁人声音 | **支持（`0.00%` EER）** | 不支持 | 不支持 | 极少支持 |
| 场景感知热词 + Kora 共享 `:18000` 显存 | **支持** | 手动切模式 | 不支持 | 不支持 |
| 开源零 Unsafe Rust + M4 个人 LoRA 飞轮 | **MIT 开源** | 闭源付费 | 闭源 | 闭源订阅 |

---

## 30 秒极速上手

1. **安装**：从 [GitHub Releases v0.2.0](https://github.com/Alan79529/whisper-flow/releases/tag/v0.2.0) 下载并运行 `WhisperFlow_0.2.0_x64-setup.exe`（`4.18 MiB`，附带 `SHA256SUMS.txt` 校验）。同一发行版还提供捆绑/独立诊断 CLI `whisper-flow-doctor.exe`（`4.02 MiB`，`whisper-flow-doctor --json --skip-sha256`）。`v0.2.0` 已发布，且 `bucket/whisper-flow.json` 已写入经校验的真实 SHA256，因此也可通过 [Scoop](https://scoop.sh) 安装：
   ```powershell
   scoop bucket add whisper-flow https://github.com/Alan79529/whisper-flow
   scoop install whisper-flow/whisper-flow
   ```
   或按下方命令从源码编译。
2. **下载旗舰模型**：点击屏幕顶部居中的安静 **`156×36`** 灵动岛胶囊 → 在 **模型与语音** 中一键下载 **`v6 Pro`**（6 GB+ 显存推荐）或 **`v5 Fast`**（4–6 GB 显存），国内自动走 `hf-mirror.com` 加速。
3. **随时开口听写**：把光标放在任意窗口（VS Code、Cursor、浏览器、Notion、微信等），按下 **`Alt+Space`**（可改 `F9` / `Ctrl+Shift+Space`，支持按一下切换或长按说话），说完自动本地转写、精准粘贴到光标处并恢复原剪贴板。

> **配合 AI 编程助手使用？** 仓库内置可复用 Agent 语音技能文档：[`skills/whisper-flow/SKILL.md`](skills/whisper-flow/SKILL.md)。

---

## 与 Kora 共享本地语音生态 *(可选 · 零重复显存)*

将 WhisperFlow 与 [**Kora**](https://github.com/Alan79529/kora)（本地个人上下文操作系统）及 [**`whisper-cs-asr`**](https://huggingface.co/xiaoli1234/whisper-cs-asr) 搭配使用时，两边共用**同一份 GPU 显存**：

- **自动复用已有 `:18000` 实例**：启动引擎前先探测 `/health`，若 Kora 或终端已启动本地服务则直接接入共享，且**退出 WhisperFlow 时绝不误杀外部实例**。
- **一键同步给 Kora（`PUT /v1/asr/config`）**：在 **设置 → 识别与热词增强** 点击「同步给 Kora 共享显存」，零配置打通双端。
- **知识库热词实时注入（`GET /v1/glossary`）**：在 IDE/文档中听写时自动将 Kora 领域术语压入 `<= 220` token 预算；Kora 未启动时静默降级，零报错干扰。

---

## 实机工程门禁数据（`v0.2.0`）

基于真实 Windows x64 编译 Release 产物（`#![forbid(unsafe_code)]` Rust + Tauri 2 + React 19）实测：

| 门禁项目 | 实测结果 |
| :--- | :--- |
| Rust 单元与并发测试（`cargo test`） | **`116 / 116` 全部通过**（`71` 单元测试 + `25` 零休眠 `state_machine_races` + `8` 录制回放 `http_contracts` + `7` `doctor_checks` + `5` `repo_contracts`，覆盖 Tauri 命令 1-to-1 对齐、`#![forbid(unsafe_code)]` 与 `docs/rules.md` 矩阵） |
| Rust 静态安全检查（`clippy --all-targets -- -D warnings`） | **0 警告 · `#![forbid(unsafe_code)]`** |
| 前端质量门禁（`tsc --noEmit` / `vitest` / `vite build`） | **`20 / 20` 全部通过**（4 态形变、拖拽阈值、启动竞态回归、诊断面板 UI、中英 i18n **0 冗余 key**） |
| Windows 150% 高分屏（`144 DPI`）焦点与 HWND 实测 | 静默 **`180×56`**（`WS_EX_NOACTIVATE=True`、`FOCUS_STOLEN=False`）→ 点击 **`404×468`**（`FOCUSED=True`）→ `Esc` **`180×56`**（`FOCUS_RETURNED=True`） |
| 发行产物与 CI 冒烟（`WhisperFlow_0.2.0_x64-setup.exe` / `whisper-flow-doctor.exe`） | **`4.18 MiB`** NSIS 安装包 + **`4.02 MiB`** 独立诊断 CLI，由 `scripts/smoke-release.ps1` 在 `windows-latest` 端到端验证（SHA256、静默安装/载荷、doctor JSON、3 秒实机启动、零残留进程、干净卸载） |

---

<details>
<summary><b>开发者源码构建与本地数据目录</b></summary>

### 环境要求
- **Windows 10 / 11**（x64）
- **Rust**（stable）+ **Node.js 20+** + [Tauri 2 前置依赖](https://v2.tauri.app/start/prerequisites/)
- 本机 [`whisper-cs-asr`](https://huggingface.co/xiaoli1234/whisper-cs-asr) 推理引擎（默认路径 `D:\workspace\oss\whisper-cs-asr`）或外部 OpenAI 兼容 ASR 服务
- *（可选）* 运行于 `http://127.0.0.1:7788` 的 [Kora](https://github.com/Alan79529/kora)

### 构建与验证命令

```powershell
# 1. 安装前端依赖
npm ci

# 2. 前端门禁校验
npm run typecheck
npm test
npm run build

# 3. Rust 门禁校验（零 unsafe、零 clippy 警告）
cd src-tauri
cargo test
cargo clippy --all-targets -- -D warnings
cd ..

# 4. 本地开发模式运行
npx --yes @tauri-apps/cli@2 dev

# 5. 构建 Windows Release 安装包与独立诊断 CLI
npx --yes @tauri-apps/cli@2 build --bundles nsis
cargo build --release --manifest-path src-tauri/Cargo.toml --bin whisper-flow-doctor

# 6. 打标签前执行本地自检与实机产物冒烟验证
src-tauri\target\release\whisper-flow-doctor.exe --json --skip-sha256
pwsh -NoProfile -ExecutionPolicy Bypass -File scripts/smoke-release.ps1 -StageFromTarget

# 7. 从已发布的 GitHub Release 下载 SHA256SUMS.txt 后同步 Scoop 清单校验值
gh release download v0.2.0 -p SHA256SUMS.txt
pwsh -NoProfile -ExecutionPolicy Bypass -File scripts/update-scoop-manifest.ps1 -Version 0.2.0 -ChecksumsPath SHA256SUMS.txt
```

`v0.2.0` 发行产物与 Scoop 同步会在推送 `v*` 标签时由 [`.github/workflows/release.yml`](.github/workflows/release.yml) 自动完成，因此第 7 步仅用于回退或本地核验。

### 本地持久化目录

| 数据项 | 存储路径 |
| :--- | :--- |
| **配置与灵动岛停靠位置** | `%LOCALAPPDATA%\WhisperFlow\settings.json` |
| **听写历史（最多保留 100 条）** | `%LOCALAPPDATA%\WhisperFlow\history.json` |
| **官方模型下载目录** | `%LOCALAPPDATA%\WhisperFlow\models\` |
| **M4 音频滚动缓存（最多 30 条）** | `%LOCALAPPDATA%\WhisperFlow\audio_cache\` |

</details>

---

## 开源协议

基于 MIT License 开源 — 详见 [LICENSE](LICENSE)。

<div align="center">
  <sub>基于 Rust、Tauri 2、React 19 与 <code>whisper-cs-asr</code> 构建。如果 WhisperFlow 提升了你的日常输入效率，欢迎点亮一颗 ⭐。</sub>
</div>
