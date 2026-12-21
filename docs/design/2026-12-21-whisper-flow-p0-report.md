# WhisperFlow P0 稳定化报告（v0.1.2）

## 改动文件

- `src-tauri/src/lib.rs`：会话取消保护、引擎 singleflight、异步启停、托盘中英、locale 事件、计时/最长录音、单实例
- `src-tauri/src/paste.rs`：Ctrl RAII、修饰键沉降、图文剪贴板备份、300ms 可配置恢复、失败回退
- `src-tauri/src/audio.rs`：120s 上限、biquad 抗混叠、短静音拦截、cpal 断麦传播
- `src-tauri/src/engine.rs` / `config.rs`：模型显示名、503/500/空转写、Kora Result、剪贴板恢复延迟
- `src/components/Dashboard.tsx` / `FloatingPill.tsx` / `lib/format.ts` / `i18n.ts` / `api/tauri.ts` / `index.html` / `index.css`
- 版本：`package.json`、`Cargo.toml`、`tauri.conf.json` → 0.1.2
- 依赖：`tauri-plugin-single-instance = "2"`

## 关键设计

- **抗混叠**：仅在 `src_rate > 16k` 时级联两级 Butterworth 低通（约 0.45×Nyquist_out），再线性抽取。
- **粘贴 RAII**：`CtrlGuard` 在 `Drop` 中释放 Control；先松开 Alt/Shift/Ctrl/Meta；非文本剪贴板备份 image；失败或 Dashboard 自粘贴只留剪贴板并提示「已复制到剪贴板，请按 Ctrl+V 粘贴」。
- **Singleflight**：独立 `EngineStartGate(tokio::Mutex)` 串行自动唤醒与首次听写，启动失败返回友好中英错误而不是后续 HTTP 连接失败。

## 验证输出

- `cargo test`：43 passed
- `cargo clippy --all-targets -- -D warnings`：通过（Finished dev profile）
- `cargo check --release`：通过（Finished release profile，含 `tauri-plugin-single-instance`）
- `npm run typecheck`：0 errors
- `npm test`：13 passed
- `npm run build`：成功

## 建议机主手测

1. Alt+Space / 按住说话：胶囊秒表每秒跳动，波形跟最新音量。
2. 听写进 Cursor / 记事本 / 微信：自动粘贴；从 Dashboard 按钮听写应不自粘贴，提示 Ctrl+V。
3. 剪贴板有图片时听写后应能恢复图片（或保留转写文本且不报静默失败）。
4. 二次启动应用应聚焦已有窗口，不抢热键、不第二份 GPU 引擎。
5. 中/英切换时胶囊与托盘文案同步；无网环境打开不卡 Google Fonts。
6. 空点热键（<300ms 或静音）不打 GPU；拔麦有中英错误；录音满 2 分钟自动停止并转写。
