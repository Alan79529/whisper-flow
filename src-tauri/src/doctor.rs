use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use chrono::Utc;
use cpal::traits::{DeviceTrait, HostTrait};
use serde::{Deserialize, Serialize};

use crate::config::{AppSettings, HistoryItem, Paths};
use crate::engine::{self, is_english_locale, strip_windows_prefix, EXTRA_MODEL_ROOTS};
use crate::models::{self, GpuInfo, HubModelCard};

const PROXY_KEYS: &[&str] = &[
    "HTTP_PROXY",
    "HTTPS_PROXY",
    "ALL_PROXY",
    "http_proxy",
    "https_proxy",
    "all_proxy",
];

const NO_PROXY_KEYS: &[&str] = &["NO_PROXY", "no_proxy"];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DoctorStatus {
    Pass,
    Warn,
    Fail,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DoctorCheck {
    pub id: String,
    pub status: DoctorStatus,
    pub title: String,
    pub summary: String,
    pub hint: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DoctorReport {
    pub version: String,
    pub locale: String,
    pub generated_at: String,
    pub overall: DoctorStatus,
    pub pass_count: usize,
    pub warn_count: usize,
    pub fail_count: usize,
    pub checks: Vec<DoctorCheck>,
}

impl DoctorReport {
    pub fn from_checks(locale: &str, checks: Vec<DoctorCheck>) -> Self {
        let pass_count = checks
            .iter()
            .filter(|c| c.status == DoctorStatus::Pass)
            .count();
        let warn_count = checks
            .iter()
            .filter(|c| c.status == DoctorStatus::Warn)
            .count();
        let fail_count = checks
            .iter()
            .filter(|c| c.status == DoctorStatus::Fail)
            .count();
        let overall = if fail_count > 0 {
            DoctorStatus::Fail
        } else if warn_count > 0 {
            DoctorStatus::Warn
        } else {
            DoctorStatus::Pass
        };
        Self {
            version: env!("CARGO_PKG_VERSION").to_string(),
            locale: normalize_locale(locale).to_string(),
            generated_at: Utc::now().to_rfc3339(),
            overall,
            pass_count,
            warn_count,
            fail_count,
            checks,
        }
    }

    pub fn exit_code(&self) -> i32 {
        if self.fail_count > 0 {
            1
        } else {
            0
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MicProbeInfo {
    pub name: String,
    pub sample_rate: u32,
    pub channels: u16,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MicProbeError {
    NoInputDevice,
    StreamConfigFailed,
}

#[derive(Debug, Clone, Default)]
pub struct DoctorOptions {
    pub skip_sha256: bool,
    pub locale_override: Option<String>,
}

/// Optional deterministic overrides for offline tests. Production calls leave these `None`.
#[derive(Debug, Clone, Default)]
pub struct DoctorProbes {
    pub mic_override: Option<Result<MicProbeInfo, MicProbeError>>,
    pub gpu_override: Option<GpuInfo>,
    pub env_override: Option<BTreeMap<String, String>>,
    pub manifest_override: Option<Vec<HubModelCard>>,
    pub extra_model_roots: Option<Vec<PathBuf>>,
}

pub fn normalize_locale(locale: &str) -> &'static str {
    if is_english_locale(locale) {
        "en"
    } else {
        "zh-CN"
    }
}

/// Strict fail-closed proxy URL sanitizer: validates RFC 3986 schemes, strict RFC 1123 / IPv6
/// host:port authorities, and safe ASCII paths. Any credentials (`user:pass@`), query/fragment
/// parameters, ambiguous `@` after `?`/`#`, or malformed structure collapses fail-closed to
/// `{scheme}***` (or `***`) so terminal logs and copied reports can never leak secrets.
pub fn sanitize_proxy_value(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return String::new();
    }
    let (scheme, rest) = match trimmed.find("://") {
        Some(pos) => {
            let candidate = &trimmed[..pos];
            if !is_valid_scheme(candidate) {
                return "***".into();
            }
            (&trimmed[..pos + 3], &trimmed[pos + 3..])
        }
        None => ("", trimmed),
    };

    let (before_qf, after_qf) = match rest.find(['?', '#']) {
        Some(idx) => (&rest[..idx], &rest[idx..]),
        None => (rest, ""),
    };

    // If `@` appears inside the query/fragment portion, fail closed rather than guessing
    // whether `?`/`#` was part of a password or a query string containing email/tokens.
    if after_qf.contains('@') {
        return format!("{scheme}***");
    }

    if let Some(at_pos) = before_qf.rfind('@') {
        let after_at = &before_qf[at_pos + 1..];
        let (authority, path) = match after_at.find('/') {
            Some(slash) => (&after_at[..slash], &after_at[slash..]),
            None => (after_at, ""),
        };
        if !is_strict_host_port(authority) || !is_safe_path(path) {
            return format!("{scheme}***");
        }
        return format!("{scheme}***@{authority}{path}");
    }

    let (authority, path) = match before_qf.find('/') {
        Some(slash) => (&before_qf[..slash], &before_qf[slash..]),
        None => (before_qf, ""),
    };
    if !is_strict_host_port(authority) || !is_safe_path(path) {
        return format!("{scheme}***");
    }
    format!("{scheme}{authority}{path}")
}

fn is_valid_scheme(scheme: &str) -> bool {
    let mut chars = scheme.chars();
    let Some(first) = chars.next() else {
        return false;
    };
    scheme.len() <= 16
        && first.is_ascii_alphabetic()
        && chars.all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '-' | '.'))
}

fn is_strict_host_port(authority: &str) -> bool {
    if authority.is_empty() {
        return false;
    }
    if let Some(rest) = authority.strip_prefix('[') {
        let Some(end) = rest.find(']') else {
            return false;
        };
        let host = &rest[..end];
        if host.is_empty()
            || !host
                .chars()
                .all(|c| c.is_ascii_hexdigit() || c == ':' || c == '.')
        {
            return false;
        }
        let after = &rest[end + 1..];
        return after.is_empty()
            || after
                .strip_prefix(':')
                .is_some_and(is_valid_port);
    }
    if authority.matches(':').count() > 1 {
        return false;
    }
    match authority.split_once(':') {
        Some((host, port)) => is_strict_hostname(host) && is_valid_port(port),
        None => is_strict_hostname(authority),
    }
}

fn is_strict_hostname(host: &str) -> bool {
    !host.is_empty()
        && !host.starts_with('.')
        && !host.ends_with('.')
        && !host.starts_with('-')
        && !host.ends_with('-')
        && host
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '-')
}

fn is_valid_port(port: &str) -> bool {
    !port.is_empty()
        && port.chars().all(|c| c.is_ascii_digit())
        && port.parse::<u16>().is_ok_and(|p| p > 0)
}

fn is_safe_path(path: &str) -> bool {
    path.is_empty()
        || (path.starts_with('/')
            && path
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '/' | '.' | '_' | '-')))
}

pub fn format_report_text(report: &DoctorReport) -> String {
    let en = is_english_locale(&report.locale);
    let mut lines = Vec::new();
    if en {
        lines.push(format!(
            "WhisperFlow Doctor v{} ({})",
            report.version, report.generated_at
        ));
        lines.push(format!(
            "Summary: {} pass, {} warn, {} fail",
            report.pass_count, report.warn_count, report.fail_count
        ));
    } else {
        lines.push(format!(
            "WhisperFlow 本地自检报告 v{} ({})",
            report.version, report.generated_at
        ));
        lines.push(format!(
            "汇总：{} 项通过，{} 项提醒，{} 项异常",
            report.pass_count, report.warn_count, report.fail_count
        ));
    }
    for check in &report.checks {
        let tag = match check.status {
            DoctorStatus::Pass => "PASS",
            DoctorStatus::Warn => "WARN",
            DoctorStatus::Fail => "FAIL",
        };
        lines.push(format!("[{tag}] {}: {}", check.title, check.summary));
        if let Some(hint) = &check.hint {
            let prefix = if en { "  Hint: " } else { "  建议：" };
            lines.push(format!("{prefix}{hint}"));
        }
    }
    lines.join("\n")
}

pub async fn run_doctor(
    settings: &AppSettings,
    paths: &Paths,
    options: DoctorOptions,
) -> DoctorReport {
    run_doctor_with_probes(settings, paths, options, DoctorProbes::default()).await
}

pub async fn run_doctor_with_probes(
    settings: &AppSettings,
    paths: &Paths,
    options: DoctorOptions,
    probes: DoctorProbes,
) -> DoctorReport {
    let locale = options
        .locale_override
        .as_deref()
        .map(normalize_locale)
        .unwrap_or_else(|| normalize_locale(&settings.locale));

    let mic_res = match probes.mic_override {
        Some(result) => result,
        None => tokio::task::spawn_blocking(probe_microphone_live)
            .await
            .unwrap_or(Err(MicProbeError::NoInputDevice)),
    };
    let mic_check = check_microphone(mic_res, locale);

    let proxy_check = check_proxy_and_port(settings, probes.env_override.as_ref(), locale);

    let gpu_info = match probes.gpu_override {
        Some(info) => info,
        None => tokio::task::spawn_blocking(models::probe_gpu_info)
            .await
            .unwrap_or(GpuInfo {
                available: false,
                name: None,
                vram_mb: None,
                recommended_model_id: "v5-turbo-fast".into(),
            }),
    };
    let gpu_check = check_gpu(&gpu_info, locale);

    let settings_model = settings.clone();
    let paths_model = paths.clone();
    let manifest_models = probes
        .manifest_override
        .unwrap_or_else(|| models::offline_fallback_manifest().models);
    let extra_roots = probes
        .extra_model_roots
        .unwrap_or_else(|| EXTRA_MODEL_ROOTS.iter().map(PathBuf::from).collect());
    let skip_sha256 = options.skip_sha256;
    let model_check = tokio::task::spawn_blocking(move || {
        check_model_integrity(
            &settings_model,
            &paths_model,
            &extra_roots,
            &manifest_models,
            skip_sha256,
            locale,
        )
    })
    .await
    .unwrap_or_else(|_| DoctorCheck {
        id: "model_integrity".into(),
        status: DoctorStatus::Fail,
        title: if is_english_locale(locale) {
            "Local Model & SHA256".into()
        } else {
            "本地模型与校验".into()
        },
        summary: if is_english_locale(locale) {
            "Model verification task failed".into()
        } else {
            "模型完整性校验任务异常中止".into()
        },
        hint: Some(if is_english_locale(locale) {
            "Retry diagnostics or verify the configured model folder.".into()
        } else {
            "请重试自检或检查已配置的模型目录".into()
        }),
    });

    let asr_kora_check = check_asr_and_kora(settings, locale).await;

    let paths_storage = paths.clone();
    let storage_check = tokio::task::spawn_blocking(move || check_storage(&paths_storage, locale))
        .await
        .unwrap_or_else(|_| DoctorCheck {
            id: "storage_health".into(),
            status: DoctorStatus::Fail,
            title: if is_english_locale(locale) {
                "Local Storage".into()
            } else {
                "本地配置与缓存目录".into()
            },
            summary: if is_english_locale(locale) {
                "Storage health check task failed".into()
            } else {
                "本地存储健康检查任务异常中止".into()
            },
            hint: None,
        });

    DoctorReport::from_checks(
        locale,
        vec![
            mic_check,
            proxy_check,
            gpu_check,
            model_check,
            asr_kora_check,
            storage_check,
        ],
    )
}

fn probe_microphone_live() -> Result<MicProbeInfo, MicProbeError> {
    let host = cpal::default_host();
    let device = host
        .default_input_device()
        .ok_or(MicProbeError::NoInputDevice)?;
    let name = device.name().unwrap_or_else(|_| "Default Microphone".into());
    let config = device
        .default_input_config()
        .map_err(|_| MicProbeError::StreamConfigFailed)?;
    Ok(MicProbeInfo {
        name,
        sample_rate: config.sample_rate().0,
        channels: config.channels(),
    })
}

fn check_microphone(result: Result<MicProbeInfo, MicProbeError>, locale: &str) -> DoctorCheck {
    let en = is_english_locale(locale);
    let title = if en {
        "Microphone Input"
    } else {
        "麦克风输入设备"
    }
    .to_string();
    match result {
        Ok(info) => DoctorCheck {
            id: "microphone".into(),
            status: DoctorStatus::Pass,
            title,
            summary: if en {
                format!(
                    "{} ({} Hz, {} ch)",
                    info.name, info.sample_rate, info.channels
                )
            } else {
                format!(
                    "已就绪：{}（{} Hz，{} 声道）",
                    info.name, info.sample_rate, info.channels
                )
            },
            hint: None,
        },
        Err(MicProbeError::NoInputDevice) => DoctorCheck {
            id: "microphone".into(),
            status: DoctorStatus::Fail,
            title,
            summary: if en {
                "No default microphone input device found".into()
            } else {
                "未检测到默认麦克风输入设备".into()
            },
            hint: Some(if en {
                "Connect a microphone and verify Windows Privacy > Microphone permissions.".into()
            } else {
                "请连接麦克风并在 Windows「隐私和安全性 → 麦克风」中允许桌面应用访问".into()
            }),
        },
        Err(MicProbeError::StreamConfigFailed) => DoctorCheck {
            id: "microphone".into(),
            status: DoctorStatus::Fail,
            title,
            summary: if en {
                "Default microphone cannot expose a readable audio stream config".into()
            } else {
                "无法读取默认麦克风的音频流配置".into()
            },
            hint: Some(if en {
                "Check if another app has exclusive microphone mode enabled in Windows Sound settings.".into()
            } else {
                "请检查系统声音设置中是否被其他应用独占麦克风，或重新插拔设备".into()
            }),
        },
    }
}

fn read_env(key: &str, env_override: Option<&BTreeMap<String, String>>) -> Option<String> {
    let raw = match env_override {
        Some(map) => map.get(key).cloned(),
        None => std::env::var(key).ok(),
    };
    raw.map(|v| v.trim().to_string()).filter(|v| !v.is_empty())
}

fn no_proxy_covers_loopback(no_proxy: &str) -> bool {
    let mut has_ipv4 = false;
    let mut has_localhost = false;
    for raw in no_proxy.split([',', ';']) {
        let entry = raw.trim().to_ascii_lowercase();
        if entry == "*" {
            return true;
        }
        let host = strip_optional_port(&entry);
        if matches!(host, "127.0.0.1" | "127.0.0.0/8" | "::1" | "[::1]") {
            has_ipv4 = true;
        }
        if host == "localhost" {
            has_localhost = true;
        }
    }
    has_ipv4 && has_localhost
}

fn strip_optional_port(entry: &str) -> &str {
    if let Some(rest) = entry.strip_prefix('[') {
        if let Some(end) = rest.find(']') {
            return &entry[..=end + 1];
        }
    }
    if entry.matches(':').count() == 1 {
        if let Some((host, port)) = entry.split_once(':') {
            if port.parse::<u16>().is_ok() {
                return host;
            }
        }
    }
    entry
}

fn check_proxy_and_port(
    settings: &AppSettings,
    env_override: Option<&BTreeMap<String, String>>,
    locale: &str,
) -> DoctorCheck {
    let en = is_english_locale(locale);
    let title = if en {
        "Port & Proxy Isolation"
    } else {
        "端口与代理隔离"
    }
    .to_string();

    if settings.asr_mode == "managed" && settings.port == 0 {
        return DoctorCheck {
            id: "proxy_port".into(),
            status: DoctorStatus::Fail,
            title,
            summary: if en {
                "Configured managed ASR port is invalid (0)".into()
            } else {
                "本地语音引擎端口配置无效 (0)".into()
            },
            hint: Some(if en {
                "Set a valid loopback port such as 18000 in Settings.".into()
            } else {
                "请在设置中配置有效本地端口（默认 18000）".into()
            }),
        };
    }

    let mut proxy_entries = Vec::new();
    let mut seen_keys = std::collections::HashSet::new();
    for key in PROXY_KEYS {
        let canonical = key.to_ascii_uppercase();
        if seen_keys.contains(&canonical) {
            continue;
        }
        if let Some(value) = read_env(key, env_override) {
            seen_keys.insert(canonical.clone());
            proxy_entries.push(format!("{canonical}={}", sanitize_proxy_value(&value)));
        }
    }

    let no_proxy = NO_PROXY_KEYS
        .iter()
        .find_map(|key| read_env(key, env_override))
        .unwrap_or_default();

    let loopback_ok = reqwest::Client::builder().no_proxy().build().is_ok();
    if !loopback_ok {
        return DoctorCheck {
            id: "proxy_port".into(),
            status: DoctorStatus::Fail,
            title,
            summary: if en {
                "Failed to construct .no_proxy() loopback HTTP client".into()
            } else {
                "无法初始化 .no_proxy() 本地回环 HTTP 客户端".into()
            },
            hint: None,
        };
    }

    let endpoint = sanitize_proxy_value(&settings.asr_url());
    if proxy_entries.is_empty() {
        return DoctorCheck {
            id: "proxy_port".into(),
            status: DoctorStatus::Pass,
            title,
            summary: if en {
                format!("Target {endpoint}; no proxy env vars set, .no_proxy() active")
            } else {
                format!("目标地址 {endpoint}；未检测到代理环境变量，本地回环 .no_proxy() 隔离正常")
            },
            hint: None,
        };
    }

    let proxy_list = proxy_entries.join(", ");
    if no_proxy_covers_loopback(&no_proxy) {
        DoctorCheck {
            id: "proxy_port".into(),
            status: DoctorStatus::Pass,
            title,
            summary: if en {
                format!(
                    "Target {endpoint}; proxy detected ({proxy_list}), NO_PROXY covers loopback & .no_proxy() active"
                )
            } else {
                format!(
                    "目标地址 {endpoint}；检测到代理（{proxy_list}），NO_PROXY 已排除回环且 .no_proxy() 生效"
                )
            },
            hint: None,
        }
    } else {
        DoctorCheck {
            id: "proxy_port".into(),
            status: DoctorStatus::Warn,
            title,
            summary: if en {
                format!(
                    "Target {endpoint}; proxy detected ({proxy_list}) without NO_PROXY=127.0.0.1,localhost"
                )
            } else {
                format!(
                    "目标地址 {endpoint}；检测到代理（{proxy_list}），且 NO_PROXY 未包含 127.0.0.1,localhost"
                )
            },
            hint: Some(if en {
                "WhisperFlow bypasses proxies on 127.0.0.1 automatically, but setting NO_PROXY=127.0.0.1,localhost prevents external tools from stalling on local ports.".into()
            } else {
                "WhisperFlow 已对 127.0.0.1 强制 .no_proxy()，但建议配置 NO_PROXY=127.0.0.1,localhost 以防外部工具被本地代理拦截".into()
            }),
        }
    }
}

fn check_gpu(gpu: &GpuInfo, locale: &str) -> DoctorCheck {
    let en = is_english_locale(locale);
    let title = if en {
        "GPU & VRAM"
    } else {
        "GPU 与显存"
    }
    .to_string();

    if gpu.available {
        let name = gpu
            .name
            .as_deref()
            .unwrap_or(if en { "NVIDIA GPU" } else { "NVIDIA 显卡" });
        let vram = gpu
            .vram_mb
            .map(|mb| format!("{:.1} GB ({mb} MB)", mb as f64 / 1024.0))
            .unwrap_or_else(|| "N/A".into());
        DoctorCheck {
            id: "gpu_vram".into(),
            status: DoctorStatus::Pass,
            title,
            summary: if en {
                format!("{name} · {vram} · Recommended: {}", gpu.recommended_model_id)
            } else {
                format!("{name} · 显存 {vram} · 推荐模型 {}", gpu.recommended_model_id)
            },
            hint: None,
        }
    } else {
        DoctorCheck {
            id: "gpu_vram".into(),
            status: DoctorStatus::Warn,
            title,
            summary: if en {
                "No NVIDIA GPU detected via nvidia-smi".into()
            } else {
                "未通过 nvidia-smi 检测到 NVIDIA GPU".into()
            },
            hint: Some(if en {
                "Use v5-turbo-fast on CPU/low-VRAM machines or point to an external ASR server.".into()
            } else {
                "无独立 NVIDIA 显卡时建议使用轻量 v5-turbo-fast 或连接外部 ASR 服务".into()
            }),
        }
    }
}

fn match_manifest_card<'a>(dir: &Path, cards: &'a [HubModelCard]) -> Option<&'a HubModelCard> {
    let normalized = strip_windows_prefix(&dir.to_string_lossy()).to_ascii_lowercase();
    let dir_name = dir
        .file_name()
        .map(|n| n.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default();
    cards.iter().find(|card| {
        let id = card.id.to_ascii_lowercase();
        let repo_leaf = card
            .path_in_repo
            .rsplit('/')
            .next()
            .unwrap_or("")
            .to_ascii_lowercase();
        dir_name == id
            || (!repo_leaf.is_empty() && dir_name == repo_leaf)
            || normalized.ends_with(&format!("\\{id}"))
            || normalized.ends_with(&format!("/{id}"))
    })
}

fn verify_model_dir(
    dir: &Path,
    cards: &[HubModelCard],
    skip_sha256: bool,
    locale: &str,
) -> DoctorCheck {
    let en = is_english_locale(locale);
    let title = if en {
        "Local Model & SHA256"
    } else {
        "本地模型与校验"
    }
    .to_string();
    let display = engine::history_model_label(&dir.to_string_lossy());
    let model_bin = dir.join("model.bin");

    if !dir.is_dir() || !model_bin.is_file() {
        return DoctorCheck {
            id: "model_integrity".into(),
            status: DoctorStatus::Fail,
            title,
            summary: if en {
                format!("Configured model directory is missing model.bin ({display})")
            } else {
                format!("当前模型目录缺失 model.bin（{display}）")
            },
            hint: Some(if en {
                "Download an official flagship pack in Voice settings or select a valid CT2 model folder.".into()
            } else {
                "请在「模型与语音」重新下载官方旗舰模型，或在设置中选择有效的 CT2 模型目录".into()
            }),
        };
    }

    if let Some(card) = match_manifest_card(dir, cards) {
        if skip_sha256 {
            let missing: Vec<String> = card
                .files
                .iter()
                .filter(|file| !dir.join(&file.name).is_file())
                .map(|file| file.name.clone())
                .collect();
            if !missing.is_empty() {
                let joined = missing.join(", ");
                return DoctorCheck {
                    id: "model_integrity".into(),
                    status: DoctorStatus::Fail,
                    title,
                    summary: if en {
                        format!("Missing required model files for {display}: {joined}")
                    } else {
                        format!("模型 {display} 缺少必需文件：{joined}")
                    },
                    hint: Some(if en {
                        "Re-download this model pack in Voice settings to restore missing files."
                            .into()
                    } else {
                        "模型文件不完整，请在「模型与语音」重新下载该模型".into()
                    }),
                };
            }
            return DoctorCheck {
                id: "model_integrity".into(),
                status: DoctorStatus::Pass,
                title,
                summary: if en {
                    format!(
                        "{display} present ({} files found; SHA256 skipped in fast mode)",
                        card.files.len()
                    )
                } else {
                    format!(
                        "模型 {display} 必需文件齐全（共 {} 个，快速模式已跳过 SHA256 校验）",
                        card.files.len()
                    )
                },
                hint: None,
            };
        }
        let mut mismatched = Vec::new();
        for file in &card.files {
            let file_path = dir.join(&file.name);
            if !file_path.is_file() || !models::verify_sha256(&file_path, &file.sha256) {
                mismatched.push(file.name.clone());
            }
        }
        if !mismatched.is_empty() {
            let joined = mismatched.join(", ");
            return DoctorCheck {
                id: "model_integrity".into(),
                status: DoctorStatus::Fail,
                title,
                summary: if en {
                    format!("SHA256 verification failed for {display}: {joined}")
                } else {
                    format!("模型 {display} SHA256 校验失败：{joined}")
                },
                hint: Some(if en {
                    "Re-download this model pack in Voice settings to repair corrupted or incomplete weights.".into()
                } else {
                    "模型权重可能损坏或下载不完整，请在「模型与语音」重新下载该模型".into()
                }),
            };
        }
        return DoctorCheck {
            id: "model_integrity".into(),
            status: DoctorStatus::Pass,
            title,
            summary: if en {
                format!("{display} verified ({} files SHA256 OK)", card.files.len())
            } else {
                format!("模型 {display} 完整（{} 个文件 SHA256 校验通过）", card.files.len())
            },
            hint: None,
        };
    }

    DoctorCheck {
        id: "model_integrity".into(),
        status: DoctorStatus::Pass,
        title,
        summary: if en {
            format!("Local CT2 model present: {display} (custom model, not in official manifest)")
        } else {
            format!("本地 CT2 模型存在：{display}（自定义本地模型，跳过官方清单校验）")
        },
        hint: None,
    }
}

fn check_model_integrity(
    settings: &AppSettings,
    paths: &Paths,
    extra_roots: &[PathBuf],
    manifest_models: &[HubModelCard],
    skip_sha256: bool,
    locale: &str,
) -> DoctorCheck {
    let en = is_english_locale(locale);
    let title = if en {
        "Local Model & SHA256"
    } else {
        "本地模型与校验"
    }
    .to_string();

    let configured = settings.model_path.trim();
    if !configured.is_empty() {
        return verify_model_dir(Path::new(configured), manifest_models, skip_sha256, locale);
    }

    let discovered = models::discover_local_models(
        &paths.models_dir(),
        extra_roots,
        &settings.repo_path,
        "v6-large-v3-pro",
    );
    if let Some(first) = discovered.models.first() {
        let mut check = verify_model_dir(
            Path::new(&first.path),
            manifest_models,
            skip_sha256,
            locale,
        );
        if check.status == DoctorStatus::Pass {
            check.status = DoctorStatus::Warn;
            check.hint = Some(if en {
                "A local model was found but no active model is selected yet; select it in Voice settings.".into()
            } else {
                "已发现本地模型但尚未选定激活模型，请在「模型与语音」中切换启用".into()
            });
        }
        return check;
    }

    DoctorCheck {
        id: "model_integrity".into(),
        status: DoctorStatus::Warn,
        title,
        summary: if en {
            "No local CT2 speech model downloaded yet".into()
        } else {
            "尚未下载本地 CT2 语音模型".into()
        },
        hint: Some(if en {
            "Open Voice settings to download v6 Pro or v5 Fast (with automatic hf-mirror fallback).".into()
        } else {
            "请展开灵动岛「模型与语音」下载官方 v6 Pro 或 v5 Fast 旗舰模型（支持 hf-mirror 自动回退）".into()
        }),
    }
}

async fn check_asr_and_kora(settings: &AppSettings, locale: &str) -> DoctorCheck {
    let en = is_english_locale(locale);
    let title = if en {
        "Voice Engine & Kora"
    } else {
        "语音引擎与 Kora 连通性"
    }
    .to_string();

    let asr_url = settings.asr_url();
    let health = engine::check_asr_health(&asr_url).await;
    let kora_ok = engine::fetch_kora_glossary(&settings.kora_server_url)
        .await
        .is_ok();

    let kora_note = if kora_ok {
        if en {
            "Kora connected"
        } else {
            "Kora 在线"
        }
    } else if en {
        "Kora offline (optional)"
    } else {
        "Kora 未启动（可选）"
    };

    if health.ok {
        let model_label = health
            .model
            .as_deref()
            .unwrap_or(if en { "loaded" } else { "已加载" });
        let device_label = health.device.as_deref().unwrap_or("unknown");
        let vram_suffix = health
            .vram_mb
            .map(|mb| format!(" · {:.0} MB", mb))
            .unwrap_or_default();
        DoctorCheck {
            id: "asr_kora_health".into(),
            status: DoctorStatus::Pass,
            title,
            summary: if en {
                format!("ASR online ({model_label}, {device_label}{vram_suffix}) · {kora_note}")
            } else {
                format!("语音引擎在线（{model_label} · {device_label}{vram_suffix}）· {kora_note}")
            },
            hint: None,
        }
    } else {
        let reason = match health.status {
            503 => {
                if en {
                    "loading weights (HTTP 503)"
                } else {
                    "正在加载模型 (HTTP 503)"
                }
            }
            0 => {
                if en {
                    "not running"
                } else {
                    "未启动或不可达"
                }
            }
            code => {
                return DoctorCheck {
                    id: "asr_kora_health".into(),
                    status: DoctorStatus::Warn,
                    title,
                    summary: if en {
                        format!("ASR returned HTTP {code} · {kora_note}")
                    } else {
                        format!("语音引擎返回 HTTP {code} · {kora_note}")
                    },
                    hint: Some(if en {
                        "Inspect engine logs in Settings or restart the voice engine.".into()
                    } else {
                        "请在设置中查看引擎日志，或尝试重启本地语音引擎".into()
                    }),
                };
            }
        };
        DoctorCheck {
            id: "asr_kora_health".into(),
            status: DoctorStatus::Warn,
            title,
            summary: if en {
                format!("ASR {reason} · {kora_note}")
            } else {
                format!("语音引擎{reason} · {kora_note}")
            },
            hint: Some(if settings.asr_mode == "managed" {
                if en {
                    "Managed mode auto-wakes the engine on first dictation, or start it manually in Voice settings.".into()
                } else {
                    "托管模式会在首次听写时自动唤醒，也可在「模型与语音」中手动启动引擎".into()
                }
            } else if en {
                "Start the external ASR server or verify the configured ASR URL in Settings.".into()
            } else {
                "请启动外部 ASR 服务，或在设置中核对 ASR 服务 URL".into()
            }),
        }
    }
}

fn check_storage(paths: &Paths, locale: &str) -> DoctorCheck {
    let en = is_english_locale(locale);
    let title = if en {
        "Local Storage"
    } else {
        "本地配置与缓存目录"
    }
    .to_string();
    let display_root = strip_windows_prefix(&paths.root.to_string_lossy());

    if fs::create_dir_all(&paths.root).is_err()
        || fs::create_dir_all(paths.audio_cache_dir()).is_err()
    {
        return DoctorCheck {
            id: "storage_health".into(),
            status: DoctorStatus::Fail,
            title,
            summary: if en {
                format!("Cannot create data directory ({display_root})")
            } else {
                format!("无法创建数据目录（{display_root}）")
            },
            hint: Some(if en {
                "Check folder write permissions and available disk space.".into()
            } else {
                "请检查目录写入权限及磁盘剩余空间".into()
            }),
        };
    }

    let probe_name = format!(".doctor-probe-{}", uuid::Uuid::new_v4());
    let root_probe = paths.root.join(&probe_name);
    let cache_probe = paths.audio_cache_dir().join(&probe_name);
    let root_write_ok = fs::write(&root_probe, b"ok").is_ok();
    let _ = fs::remove_file(&root_probe);
    let cache_write_ok = fs::write(&cache_probe, b"ok").is_ok();
    let _ = fs::remove_file(&cache_probe);
    if !root_write_ok || !cache_write_ok {
        return DoctorCheck {
            id: "storage_health".into(),
            status: DoctorStatus::Fail,
            title,
            summary: if en {
                format!("Data directory is not writable ({display_root})")
            } else {
                format!("数据目录不可写（{display_root}）")
            },
            hint: Some(if en {
                "Ensure antivirus or folder permissions do not block writes under %LOCALAPPDATA%\\WhisperFlow.".into()
            } else {
                "请确认安全软件或系统权限未拦截 %LOCALAPPDATA%\\WhisperFlow 写入".into()
            }),
        };
    }

    let mut corrupt_files = Vec::new();
    let settings_file = paths.settings_file();
    if settings_file.is_file() {
        let valid = fs::read_to_string(&settings_file)
            .ok()
            .and_then(|raw| serde_json::from_str::<AppSettings>(&raw).ok())
            .is_some();
        if !valid {
            corrupt_files.push("settings.json");
        }
    }
    let history_file = paths.history_file();
    if history_file.is_file() {
        let valid = fs::read_to_string(&history_file)
            .ok()
            .and_then(|raw| serde_json::from_str::<Vec<HistoryItem>>(&raw).ok())
            .is_some();
        if !valid {
            corrupt_files.push("history.json");
        }
    }

    if !corrupt_files.is_empty() {
        let list = corrupt_files.join(", ");
        return DoctorCheck {
            id: "storage_health".into(),
            status: DoctorStatus::Warn,
            title,
            summary: if en {
                format!("Directory writable ({display_root}), but unreadable JSON in {list}")
            } else {
                format!("目录可写（{display_root}），但 {list} JSON 格式损坏")
            },
            hint: Some(if en {
                "WhisperFlow will fall back to safe defaults on next save.".into()
            } else {
                "下次保存设置或历史时将自动以默认安全格式重写".into()
            }),
        };
    }

    DoctorCheck {
        id: "storage_health".into(),
        status: DoctorStatus::Pass,
        title,
        summary: if en {
            format!("Config, history, and audio cache writable ({display_root})")
        } else {
            format!("配置、历史与音频缓存目录读写正常（{display_root}）")
        },
        hint: None,
    }
}
