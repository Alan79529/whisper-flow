use std::collections::HashSet;
use std::fs::{self, File, OpenOptions};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::config::DEFAULT_HUB_REPO_ID;
use crate::engine::{is_english_locale, strip_windows_prefix};

const CREATE_NO_WINDOW: u32 = 0x0800_0000;
const MODEL_WALK_DEPTH: usize = 4;
const PROGRESS_THROTTLE: Duration = Duration::from_millis(150);
const DEV_V6_EXPORT: &str = r"D:\hf_cache\exported\v6\exp13_v6_large_v3_grpo\ct2_int8_fp16";
const DEV_V5_EXPORT: &str = r"D:\hf_cache\exported\v5\exp10_tech_overlap_sft\ct2_int8_fp16";
const HF_MIRROR: &str = "https://hf-mirror.com";
const HF_OFFICIAL: &str = "https://huggingface.co";

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct GpuInfo {
    pub available: bool,
    pub name: Option<String>,
    pub vram_mb: Option<u64>,
    pub recommended_model_id: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct HubFileSpec {
    pub name: String,
    pub size_bytes: u64,
    pub sha256: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct HubModelCard {
    pub id: String,
    pub display_name: String,
    pub tier: String,
    pub base_model: String,
    pub decoder_layers: u32,
    pub quantization: String,
    pub path_in_repo: String,
    pub min_vram_gb: f32,
    pub recommended_vram_gb: f32,
    pub size_mb: Option<f64>,
    pub notes: String,
    pub files: Vec<HubFileSpec>,
    pub installed: bool,
    pub local_path: Option<String>,
    pub recommended: bool,
    pub active: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ModelHubSnapshot {
    pub repo_id: String,
    pub updated_at: String,
    pub default_model: String,
    pub mirrors: Vec<String>,
    pub models: Vec<HubModelCard>,
    pub gpu: GpuInfo,
    pub offline_fallback: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct DownloadProgress {
    pub model_id: String,
    pub file_name: String,
    pub file_index: usize,
    pub file_count: usize,
    pub downloaded_bytes: u64,
    pub total_bytes: u64,
    pub percent: f32,
    pub mirror: String,
    pub stage: String,
    pub message: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct DiscoveredModel {
    pub path: String,
    pub name: String,
    pub tier: String,
    pub size_mb: f64,
    pub recommended: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct DiscoverResult {
    pub models: Vec<DiscoveredModel>,
    pub repo_path: String,
    pub recommended_model: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
struct ManifestFile {
    #[serde(default)]
    repo_id: String,
    #[serde(default)]
    updated_at: String,
    #[serde(default)]
    default_model: String,
    #[serde(default)]
    mirrors: Vec<String>,
    #[serde(default)]
    models: Vec<ManifestModel>,
}

#[derive(Debug, Clone, Deserialize)]
struct ManifestModel {
    id: String,
    #[serde(default)]
    display_name: String,
    #[serde(default)]
    tier: String,
    #[serde(default)]
    base_model: String,
    #[serde(default)]
    decoder_layers: u32,
    #[serde(default)]
    quantization: String,
    #[serde(default)]
    path_in_repo: String,
    #[serde(default)]
    min_vram_gb: f32,
    #[serde(default)]
    recommended_vram_gb: f32,
    #[serde(default)]
    size_mb: Option<f64>,
    #[serde(default)]
    notes: String,
    #[serde(default)]
    files: Vec<HubFileSpec>,
}

pub fn probe_gpu_info() -> GpuInfo {
    match run_nvidia_smi() {
        Some(output) => parse_nvidia_smi_csv(&output),
        None => GpuInfo {
            available: false,
            name: None,
            vram_mb: None,
            recommended_model_id: "v5-turbo-fast".into(),
        },
    }
}

pub fn parse_nvidia_smi_csv(output: &str) -> GpuInfo {
    let line = output
        .lines()
        .map(str::trim)
        .find(|line| !line.is_empty())
        .unwrap_or("");
    if line.is_empty() {
        return GpuInfo {
            available: false,
            name: None,
            vram_mb: None,
            recommended_model_id: "v5-turbo-fast".into(),
        };
    }
    let mut parts = line.split(',').map(str::trim);
    let name = parts.next().filter(|s| !s.is_empty()).map(ToString::to_string);
    let vram_mb = parts.next().and_then(|raw| raw.parse::<u64>().ok());
    let recommended = if vram_mb.unwrap_or(0) >= 6000 {
        "v6-large-v3-pro"
    } else {
        "v5-turbo-fast"
    };
    GpuInfo {
        available: name.is_some() || vram_mb.is_some(),
        name,
        vram_mb,
        recommended_model_id: recommended.into(),
    }
}

fn run_nvidia_smi() -> Option<String> {
    let mut cmd = Command::new("nvidia-smi");
    cmd.args([
        "--query-gpu=name,memory.total",
        "--format=csv,noheader,nounits",
    ])
    .stdin(Stdio::null())
    .stdout(Stdio::piped())
    .stderr(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    let output = cmd.output().ok()?;
    if !output.status.success() {
        return None;
    }
    String::from_utf8(output.stdout).ok()
}

pub fn ordered_mirrors(preferred: &str, manifest_mirrors: &[String]) -> Vec<String> {
    let preferred = preferred.trim().to_ascii_lowercase();
    let mut ordered = match preferred.as_str() {
        "hf-mirror" | "hf-mirror.com" | "https://hf-mirror.com" => {
            vec![HF_MIRROR.into(), HF_OFFICIAL.into()]
        }
        "huggingface" | "huggingface.co" | "https://huggingface.co" => {
            vec![HF_OFFICIAL.into(), HF_MIRROR.into()]
        }
        _ => {
            if manifest_mirrors.is_empty() {
                vec![HF_OFFICIAL.into(), HF_MIRROR.into()]
            } else {
                manifest_mirrors.to_vec()
            }
        }
    };
    ordered = ordered
        .into_iter()
        .map(|mirror| normalize_mirror_base(&mirror))
        .filter(|mirror| !mirror.is_empty())
        .collect();
    dedupe_keep_order(ordered)
}

fn normalize_mirror_base(mirror: &str) -> String {
    let trimmed = mirror.trim().trim_end_matches('/');
    if trimmed.is_empty() {
        return String::new();
    }
    if trimmed.starts_with("http://") || trimmed.starts_with("https://") {
        trimmed.to_string()
    } else {
        format!("https://{trimmed}")
    }
}

fn dedupe_keep_order(items: Vec<String>) -> Vec<String> {
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for item in items {
        let key = item.to_ascii_lowercase();
        if seen.insert(key) {
            out.push(item);
        }
    }
    out
}

pub fn offline_fallback_manifest() -> ModelHubSnapshot {
    let gpu = GpuInfo {
        available: false,
        name: None,
        vram_mb: None,
        recommended_model_id: "v5-turbo-fast".into(),
    };
    snapshot_from_manifest(embedded_manifest(), gpu, "", Path::new(""), true)
}

fn embedded_manifest() -> ManifestFile {
    ManifestFile {
        repo_id: DEFAULT_HUB_REPO_ID.into(),
        updated_at: "2026-12-25".into(),
        default_model: "v6-large-v3-pro".into(),
        mirrors: vec![HF_OFFICIAL.into(), HF_MIRROR.into()],
        models: vec![
            ManifestModel {
                id: "v6-large-v3-pro".into(),
                display_name: "Whisper-CS v6 Large-v3 (pro)".into(),
                tier: "pro".into(),
                base_model: "openai/whisper-large-v3".into(),
                decoder_layers: 32,
                quantization: "int8_float16".into(),
                path_in_repo: "models/v6-large-v3-int8_fp16".into(),
                min_vram_gb: 3.0,
                recommended_vram_gb: 6.0,
                size_mb: Some(1484.2),
                notes: "32-layer flagship, int8_float16".into(),
                files: vec![
                    HubFileSpec {
                        name: "config.json".into(),
                        size_bytes: 2457,
                        sha256: "e21f9f0cf1df39fb717851d7232e0593eedf41621950b8306dfbbe4eb3e9df24"
                            .into(),
                    },
                    HubFileSpec {
                        name: "model.bin".into(),
                        size_bytes: 1_551_326_177,
                        sha256: "021039cc74753c5482b41be49c875d5ae45d1a756cc553694fbe0fcf8dc46e14"
                            .into(),
                    },
                    HubFileSpec {
                        name: "preprocessor_config.json".into(),
                        size_bytes: 357,
                        sha256: "654cf18d3e163b948ceaf9766da56ce0b52de265d58673cf61c9376f126bd499"
                            .into(),
                    },
                    HubFileSpec {
                        name: "tokenizer.json".into(),
                        size_bytes: 3_930_645,
                        sha256: "5c1bf30c9e716e1477bedef846b01be0013daecb89e9e3ef7ab89b23c178df1b"
                            .into(),
                    },
                    HubFileSpec {
                        name: "vocabulary.json".into(),
                        size_bytes: 1_068_114,
                        sha256: "c69260f2ab26d659b7c398f9a2b2b48ed0df16c3b47d7326782fd9cba71690c1"
                            .into(),
                    },
                ],
            },
            ManifestModel {
                id: "v5-turbo-fast".into(),
                display_name: "Whisper-CS v5 Turbo (fast)".into(),
                tier: "fast".into(),
                base_model: "openai/whisper-large-v3-turbo".into(),
                decoder_layers: 4,
                quantization: "int8_float16".into(),
                path_in_repo: "models/v5-turbo-int8_fp16".into(),
                min_vram_gb: 2.0,
                recommended_vram_gb: 4.0,
                size_mb: Some(781.1),
                notes: "4-layer fast flagship, int8_float16".into(),
                files: vec![
                    HubFileSpec {
                        name: "config.json".into(),
                        size_bytes: 2326,
                        sha256: "5246fe2ac8239d03f74f3e2e215e63f9cc25c8dfcdbb432c5bcd3dfb80ab0b16"
                            .into(),
                    },
                    HubFileSpec {
                        name: "model.bin".into(),
                        size_bytes: 814_054_531,
                        sha256: "9f6c9a4929d6dcce9628f9cb5892f7a4afc3354abcc22d4f021bbedf35f1c281"
                            .into(),
                    },
                    HubFileSpec {
                        name: "preprocessor_config.json".into(),
                        size_bytes: 357,
                        sha256: "654cf18d3e163b948ceaf9766da56ce0b52de265d58673cf61c9376f126bd499"
                            .into(),
                    },
                    HubFileSpec {
                        name: "tokenizer.json".into(),
                        size_bytes: 3_930_645,
                        sha256: "5c1bf30c9e716e1477bedef846b01be0013daecb89e9e3ef7ab89b23c178df1b"
                            .into(),
                    },
                    HubFileSpec {
                        name: "vocabulary.json".into(),
                        size_bytes: 1_068_114,
                        sha256: "c69260f2ab26d659b7c398f9a2b2b48ed0df16c3b47d7326782fd9cba71690c1"
                            .into(),
                    },
                ],
            },
        ],
    }
}

pub async fn fetch_model_hub(
    repo_id: &str,
    preferred_mirror: &str,
    active_model_path: &str,
    models_dir: &Path,
) -> ModelHubSnapshot {
    let gpu = probe_gpu_info();
    let repo = if repo_id.trim().is_empty() {
        DEFAULT_HUB_REPO_ID
    } else {
        repo_id.trim()
    };
    match fetch_live_manifest(repo, preferred_mirror).await {
        Ok(manifest) => snapshot_from_manifest(manifest, gpu, active_model_path, models_dir, false),
        Err(_) => {
            let mut snapshot = offline_fallback_manifest();
            snapshot.repo_id = repo.to_string();
            snapshot.gpu = gpu;
            for model in &mut snapshot.models {
                let (installed, local_path) = detect_installed_model(models_dir, &model.id);
                model.installed = installed;
                model.active = local_path
                    .as_deref()
                    .is_some_and(|path| paths_equal(path, active_model_path))
                    || paths_equal(
                        &models_dir.join(&model.id).to_string_lossy(),
                        active_model_path,
                    );
                model.local_path = local_path;
                model.recommended = model.id == snapshot.gpu.recommended_model_id;
            }
            snapshot
        }
    }
}

async fn fetch_live_manifest(repo_id: &str, preferred_mirror: &str) -> Result<ManifestFile, String> {
    let client = external_http_client(Duration::from_secs(8), Some(Duration::from_secs(15)))?;
    let mirrors = ordered_mirrors(preferred_mirror, &[]);
    let mut last_error = String::from("manifest unavailable");
    for mirror in mirrors {
        let url = format!("{mirror}/{repo_id}/resolve/main/manifest.json");
        match client.get(&url).send().await {
            Ok(resp) if resp.status().is_success() => match resp.json::<ManifestFile>().await {
                Ok(manifest) if !manifest.models.is_empty() => return Ok(manifest),
                Ok(_) => last_error = "empty manifest".into(),
                Err(_) => last_error = "invalid manifest".into(),
            },
            Ok(resp) => last_error = format!("HTTP {}", resp.status().as_u16()),
            Err(_) => last_error = "network".into(),
        }
    }
    Err(last_error)
}

fn snapshot_from_manifest(
    manifest: ManifestFile,
    gpu: GpuInfo,
    active_model_path: &str,
    models_dir: &Path,
    offline_fallback: bool,
) -> ModelHubSnapshot {
    let models = manifest
        .models
        .into_iter()
        .map(|model| {
            let (installed, local_path) = detect_installed_model(models_dir, &model.id);
            let active = local_path
                .as_deref()
                .is_some_and(|path| paths_equal(path, active_model_path))
                || paths_equal(&models_dir.join(&model.id).to_string_lossy(), active_model_path);
            let display_name = if model.display_name.trim().is_empty() {
                model.id.clone()
            } else {
                model.display_name
            };
            HubModelCard {
                recommended: model.id == gpu.recommended_model_id,
                active,
                installed,
                local_path,
                id: model.id,
                display_name,
                tier: model.tier,
                base_model: model.base_model,
                decoder_layers: model.decoder_layers,
                quantization: model.quantization,
                path_in_repo: model.path_in_repo,
                min_vram_gb: model.min_vram_gb,
                recommended_vram_gb: model.recommended_vram_gb,
                size_mb: model.size_mb,
                notes: model.notes,
                files: model.files,
            }
        })
        .collect();
    ModelHubSnapshot {
        repo_id: if manifest.repo_id.trim().is_empty() {
            DEFAULT_HUB_REPO_ID.into()
        } else {
            manifest.repo_id
        },
        updated_at: manifest.updated_at,
        default_model: if manifest.default_model.trim().is_empty() {
            "v6-large-v3-pro".into()
        } else {
            manifest.default_model
        },
        mirrors: if manifest.mirrors.is_empty() {
            vec![HF_OFFICIAL.into(), HF_MIRROR.into()]
        } else {
            manifest.mirrors
        },
        models,
        gpu,
        offline_fallback,
    }
}

fn detect_installed_model(models_dir: &Path, model_id: &str) -> (bool, Option<String>) {
    let hub_dir = models_dir.join(model_id);
    if hub_dir.join("model.bin").is_file() {
        return (true, Some(strip_windows_prefix(&hub_dir.to_string_lossy())));
    }
    let dev = match model_id {
        "v6-large-v3-pro" => PathBuf::from(DEV_V6_EXPORT),
        "v5-turbo-fast" => PathBuf::from(DEV_V5_EXPORT),
        _ => return (false, None),
    };
    if dev.join("model.bin").is_file() {
        (true, Some(strip_windows_prefix(&dev.to_string_lossy())))
    } else {
        (false, None)
    }
}

pub fn paths_equal(left: &str, right: &str) -> bool {
    normalize_path_key(left) == normalize_path_key(right) && !normalize_path_key(left).is_empty()
}

fn normalize_path_key(path: &str) -> String {
    strip_windows_prefix(path)
        .replace('/', "\\")
        .trim_end_matches('\\')
        .to_ascii_lowercase()
}

pub async fn download_hub_model<F>(
    repo_id: &str,
    model_id: &str,
    preferred_mirror: &str,
    models_dir: &Path,
    locale: &str,
    cancel: Arc<AtomicBool>,
    on_progress: F,
) -> Result<PathBuf, String>
where
    F: Fn(DownloadProgress) + Send + Sync,
{
    if cancel.load(Ordering::SeqCst) {
        return Err(format_download_cancelled(locale));
    }
    let repo = if repo_id.trim().is_empty() {
        DEFAULT_HUB_REPO_ID
    } else {
        repo_id.trim()
    };
    let manifest = fetch_live_manifest(repo, preferred_mirror)
        .await
        .map_err(|_| format_download_offline(locale))?;
    let model = manifest
        .models
        .iter()
        .find(|item| item.id == model_id)
        .ok_or_else(|| format_download_missing_model(locale))?;
    if model.files.is_empty() {
        return Err(format_download_missing_files(locale));
    }

    let target_dir = models_dir.join(model_id);
    fs::create_dir_all(&target_dir).map_err(|_| format_download_io(locale))?;
    let total_bytes = model.files.iter().map(|file| file.size_bytes).sum::<u64>();
    let mirrors = ordered_mirrors(preferred_mirror, &manifest.mirrors);
    let client = external_http_client(Duration::from_secs(8), None)?;
    let mut completed_bytes = 0u64;
    let file_count = model.files.len();

    for (index, file) in model.files.iter().enumerate() {
        if cancel.load(Ordering::SeqCst) {
            return Err(format_download_cancelled(locale));
        }
        let final_path = target_dir.join(&file.name);
        if final_path.is_file() && verify_sha256(&final_path, &file.sha256) {
            completed_bytes = completed_bytes.saturating_add(file.size_bytes);
            emit_progress(
                &on_progress,
                model_id,
                &file.name,
                index,
                file_count,
                completed_bytes,
                total_bytes,
                "",
                "downloading",
                None,
            );
            continue;
        }

        download_one_file(
            &client,
            repo,
            model,
            file,
            &mirrors,
            &target_dir,
            locale,
            &cancel,
            &on_progress,
            model_id,
            index,
            file_count,
            completed_bytes,
            total_bytes,
        )
        .await?;
        completed_bytes = completed_bytes.saturating_add(file.size_bytes);
    }

    emit_progress(
        &on_progress,
        model_id,
        "",
        file_count.saturating_sub(1),
        file_count,
        total_bytes,
        total_bytes,
        "",
        "done",
        None,
    );
    Ok(target_dir)
}

#[allow(clippy::too_many_arguments)]
async fn download_one_file<F>(
    client: &reqwest::Client,
    repo_id: &str,
    model: &ManifestModel,
    file: &HubFileSpec,
    mirrors: &[String],
    target_dir: &Path,
    locale: &str,
    cancel: &AtomicBool,
    on_progress: &F,
    model_id: &str,
    file_index: usize,
    file_count: usize,
    completed_bytes: u64,
    total_bytes: u64,
) -> Result<(), String>
where
    F: Fn(DownloadProgress) + Send + Sync,
{
    let part_path = target_dir.join(format!("{}.part", file.name));
    let final_path = target_dir.join(&file.name);
    let rel = format!(
        "{}/{}",
        model.path_in_repo.trim_matches('/'),
        file.name.trim_start_matches('/')
    );
    let mut last_error = format_download_failed(locale);

    for mirror in mirrors {
        if cancel.load(Ordering::SeqCst) {
            return Err(format_download_cancelled(locale));
        }
        let url = format!("{mirror}/{repo_id}/resolve/main/{rel}");
        match stream_file_from_mirror(
            client,
            &url,
            &part_path,
            file,
            cancel,
            on_progress,
            model_id,
            file_index,
            file_count,
            completed_bytes,
            total_bytes,
            mirror,
        )
        .await
        {
            Ok(()) => {
                emit_progress(
                    on_progress,
                    model_id,
                    &file.name,
                    file_index,
                    file_count,
                    completed_bytes.saturating_add(file.size_bytes),
                    total_bytes,
                    mirror,
                    "verifying",
                    None,
                );
                if !verify_sha256(&part_path, &file.sha256) {
                    let _ = fs::remove_file(&part_path);
                    last_error = format_download_checksum(locale);
                    continue;
                }
                if final_path.exists() {
                    let _ = fs::remove_file(&final_path);
                }
                fs::rename(&part_path, &final_path).map_err(|_| format_download_io(locale))?;
                return Ok(());
            }
            Err(error) if error == "cancelled" => {
                return Err(format_download_cancelled(locale));
            }
            Err(error) => {
                last_error = map_download_error(&error, locale);
            }
        }
    }
    Err(last_error)
}

#[allow(clippy::too_many_arguments)]
async fn stream_file_from_mirror<F>(
    client: &reqwest::Client,
    url: &str,
    part_path: &Path,
    file: &HubFileSpec,
    cancel: &AtomicBool,
    on_progress: &F,
    model_id: &str,
    file_index: usize,
    file_count: usize,
    completed_bytes: u64,
    total_bytes: u64,
    mirror: &str,
) -> Result<(), String>
where
    F: Fn(DownloadProgress) + Send + Sync,
{
    let mut offset = fs::metadata(part_path).map(|meta| meta.len()).unwrap_or(0);
    if offset > file.size_bytes {
        let _ = fs::remove_file(part_path);
        offset = 0;
    }
    let mut request = client.get(url);
    if offset > 0 && offset < file.size_bytes {
        request = request.header(reqwest::header::RANGE, format!("bytes={offset}-"));
    } else if offset >= file.size_bytes && file.size_bytes > 0 {
        return Ok(());
    }

    let mut resp = request.send().await.map_err(|_| "network".to_string())?;
    let status = resp.status().as_u16();
    if status == 416 {
        let _ = fs::remove_file(part_path);
        offset = 0;
        resp = client
            .get(url)
            .send()
            .await
            .map_err(|_| "network".to_string())?;
    } else if !(status == 200 || status == 206) {
        return Err(format!("HTTP {status}"));
    }

    let append = resp.status().as_u16() == 206 && offset > 0;
    if !append {
        offset = 0;
    }
    let mut output = if append {
        OpenOptions::new()
            .create(true)
            .append(true)
            .open(part_path)
            .map_err(|_| "io".to_string())?
    } else {
        File::create(part_path).map_err(|_| "io".to_string())?
    };

    let mut downloaded = offset;
    let mut last_emit = Instant::now()
        .checked_sub(PROGRESS_THROTTLE)
        .unwrap_or_else(Instant::now);
    loop {
        if cancel.load(Ordering::SeqCst) {
            return Err("cancelled".into());
        }
        let chunk = resp.chunk().await.map_err(|_| "network".to_string())?;
        let Some(chunk) = chunk else {
            break;
        };
        output.write_all(&chunk).map_err(|_| "io".to_string())?;
        downloaded = downloaded.saturating_add(chunk.len() as u64);
        if last_emit.elapsed() >= PROGRESS_THROTTLE {
            emit_progress(
                on_progress,
                model_id,
                &file.name,
                file_index,
                file_count,
                completed_bytes.saturating_add(downloaded),
                total_bytes,
                mirror,
                "downloading",
                None,
            );
            last_emit = Instant::now();
        }
    }
    output.flush().map_err(|_| "io".to_string())?;
    emit_progress(
        on_progress,
        model_id,
        &file.name,
        file_index,
        file_count,
        completed_bytes.saturating_add(downloaded),
        total_bytes,
        mirror,
        "downloading",
        None,
    );
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn emit_progress<F>(
    on_progress: &F,
    model_id: &str,
    file_name: &str,
    file_index: usize,
    file_count: usize,
    downloaded_bytes: u64,
    total_bytes: u64,
    mirror: &str,
    stage: &str,
    message: Option<String>,
) where
    F: Fn(DownloadProgress) + Send + Sync,
{
    let percent = if total_bytes == 0 {
        0.0
    } else {
        ((downloaded_bytes as f64 / total_bytes as f64) * 100.0) as f32
    };
    on_progress(DownloadProgress {
        model_id: model_id.to_string(),
        file_name: file_name.to_string(),
        file_index,
        file_count,
        downloaded_bytes,
        total_bytes,
        percent: percent.clamp(0.0, 100.0),
        mirror: mirror.to_string(),
        stage: stage.to_string(),
        message,
    });
}

pub fn verify_sha256(path: &Path, expected: &str) -> bool {
    let expected = expected.trim();
    if expected.is_empty() {
        return false;
    }
    let Ok(mut file) = File::open(path) else {
        return false;
    };
    let mut hasher = Sha256::new();
    let mut buf = [0u8; 64 * 1024];
    loop {
        match file.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => hasher.update(&buf[..n]),
            Err(_) => return false,
        }
    }
    format!("{:x}", hasher.finalize()).eq_ignore_ascii_case(expected)
}

pub fn discover_local_models(
    models_dir: &Path,
    extra_roots: &[PathBuf],
    repo_path: &str,
    recommended_id: &str,
) -> DiscoverResult {
    let mut roots = vec![models_dir.to_path_buf()];
    roots.extend(extra_roots.iter().cloned());
    let mut models = Vec::new();
    let mut seen = HashSet::new();
    for root in roots {
        for dir in walk_model_dirs(&root, MODEL_WALK_DEPTH) {
            let path = strip_windows_prefix(&dir.to_string_lossy());
            if !seen.insert(path.to_ascii_lowercase()) {
                continue;
            }
            let name = crate::engine::model_dir_display_name(&dir, &path);
            let tier = classify_model_tier(&name, &path);
            let recommended = is_recommended_model(&name, &path, recommended_id);
            models.push(DiscoveredModel {
                path,
                name,
                tier,
                size_mb: dir_size_mb(&dir),
                recommended,
            });
        }
    }
    models.sort_by(|a, b| {
        b.recommended
            .cmp(&a.recommended)
            .then(tier_rank(&a.tier).cmp(&tier_rank(&b.tier)))
            .then(a.name.cmp(&b.name))
    });
    let recommended_model = models
        .iter()
        .find(|model| model.recommended)
        .or_else(|| models.first())
        .map(|model| model.path.clone());
    let repo = PathBuf::from(repo_path);
    let repo_path = if repo.is_dir() {
        strip_windows_prefix(&repo.to_string_lossy())
    } else {
        repo_path.to_string()
    };
    DiscoverResult {
        models,
        repo_path,
        recommended_model,
    }
}

fn classify_model_tier(name: &str, path: &str) -> String {
    let haystack = format!("{name} {path}").to_ascii_lowercase();
    if haystack.contains("v6-large-v3-pro") || haystack.contains("exp13") {
        "pro".into()
    } else if haystack.contains("v5-turbo-fast") || haystack.contains("exp10") {
        "fast".into()
    } else if haystack.contains("soup_") {
        "specialist".into()
    } else {
        "local".into()
    }
}

fn is_recommended_model(name: &str, path: &str, recommended_id: &str) -> bool {
    let haystack = format!("{name} {path}").to_ascii_lowercase();
    let recommended = recommended_id.to_ascii_lowercase();
    if haystack.contains(&recommended) {
        return true;
    }
    match recommended.as_str() {
        "v6-large-v3-pro" => haystack.contains("exp13") || haystack.contains("v6-large-v3"),
        "v5-turbo-fast" => haystack.contains("exp10") || haystack.contains("v5-turbo"),
        _ => false,
    }
}

fn tier_rank(tier: &str) -> u8 {
    match tier {
        "pro" => 0,
        "fast" => 1,
        "specialist" => 2,
        _ => 3,
    }
}

fn dir_size_mb(dir: &Path) -> f64 {
    let bytes = dir_size_bytes(dir);
    ((bytes as f64 / (1024.0 * 1024.0)) * 10.0).round() / 10.0
}

fn dir_size_bytes(dir: &Path) -> u64 {
    let Ok(entries) = fs::read_dir(dir) else {
        return 0;
    };
    let mut total = 0u64;
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_file() {
            total = total.saturating_add(entry.metadata().map(|meta| meta.len()).unwrap_or(0));
        }
    }
    total
}

fn walk_model_dirs(root: &Path, max_depth: usize) -> Vec<PathBuf> {
    let mut found = Vec::new();
    walk_model_dirs_rec(root, 0, max_depth, &mut found);
    found
}

fn walk_model_dirs_rec(dir: &Path, depth: usize, max_depth: usize, found: &mut Vec<PathBuf>) {
    if depth > max_depth {
        return;
    }
    if dir.join("model.bin").is_file() {
        found.push(dir.to_path_buf());
        return;
    }
    if depth == max_depth {
        return;
    }
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            walk_model_dirs_rec(&path, depth + 1, max_depth, found);
        }
    }
}

fn external_http_client(
    connect_timeout: Duration,
    timeout: Option<Duration>,
) -> Result<reqwest::Client, String> {
    let mut builder = reqwest::Client::builder().connect_timeout(connect_timeout);
    if let Some(timeout) = timeout {
        builder = builder.timeout(timeout);
    }
    builder.build().map_err(|_| "http client".into())
}

pub fn format_download_cancelled(locale: &str) -> String {
    if is_english_locale(locale) {
        "Download cancelled".into()
    } else {
        "下载已取消".into()
    }
}

fn format_download_offline(locale: &str) -> String {
    if is_english_locale(locale) {
        "Could not fetch the model catalog. Check the network or switch mirrors and retry.".into()
    } else {
        "无法获取模型目录，请检查网络或切换镜像后重试".into()
    }
}

fn format_download_missing_model(locale: &str) -> String {
    if is_english_locale(locale) {
        "The selected model is not in the catalog.".into()
    } else {
        "目录中找不到所选模型".into()
    }
}

fn format_download_missing_files(locale: &str) -> String {
    if is_english_locale(locale) {
        "The model file list is unavailable. Check the network and retry.".into()
    } else {
        "当前无法获取模型文件列表，请检查网络后重试".into()
    }
}

fn format_download_failed(locale: &str) -> String {
    if is_english_locale(locale) {
        "Could not download the model. Check the network or switch mirrors and retry.".into()
    } else {
        "无法下载模型，请检查网络或切换镜像后重试".into()
    }
}

fn format_download_checksum(locale: &str) -> String {
    if is_english_locale(locale) {
        "Model file checksum mismatch, please download again.".into()
    } else {
        "模型文件校验失败，请重新下载".into()
    }
}

fn format_download_io(locale: &str) -> String {
    if is_english_locale(locale) {
        "Could not write the model files to disk.".into()
    } else {
        "无法写入模型文件，请检查磁盘空间".into()
    }
}

pub fn map_download_error(error: &str, locale: &str) -> String {
    if error == "cancelled" || error == format_download_cancelled(locale) {
        format_download_cancelled(locale)
    } else if error.contains("checksum") || error.contains("校验") {
        error.to_string()
    } else if error.starts_with("HTTP ")
        || error == "network"
        || error == "io"
        || error.contains("error sending request")
        || error.contains("http")
    {
        format_download_failed(locale)
    } else {
        error.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn scratch() -> PathBuf {
        let dir = std::env::temp_dir().join(format!("wf-models-{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn touch_model(dir: &Path, bytes: &[u8]) {
        fs::create_dir_all(dir).unwrap();
        fs::write(dir.join("model.bin"), bytes).unwrap();
    }

    #[test]
    fn parses_nvidia_smi_csv_and_recommends_by_vram() {
        let high = parse_nvidia_smi_csv("NVIDIA Test GPU, 8188\n");
        assert!(high.available);
        assert_eq!(high.name.as_deref(), Some("NVIDIA Test GPU"));
        assert_eq!(high.vram_mb, Some(8188));
        assert_eq!(high.recommended_model_id, "v6-large-v3-pro");

        let low = parse_nvidia_smi_csv("Laptop GPU, 4096");
        assert_eq!(low.recommended_model_id, "v5-turbo-fast");

        let empty = parse_nvidia_smi_csv("  ");
        assert!(!empty.available);
        assert_eq!(empty.recommended_model_id, "v5-turbo-fast");
    }

    #[test]
    fn probe_gpu_info_never_panics() {
        let info = probe_gpu_info();
        assert!(
            info.recommended_model_id == "v6-large-v3-pro"
                || info.recommended_model_id == "v5-turbo-fast"
        );
    }

    #[test]
    fn ordered_mirrors_respects_preference_and_dedupes() {
        let manifest = vec![
            "https://huggingface.co".into(),
            "https://hf-mirror.com".into(),
            "https://huggingface.co/".into(),
        ];
        assert_eq!(
            ordered_mirrors("hf-mirror", &manifest),
            vec!["https://hf-mirror.com", "https://huggingface.co"]
        );
        assert_eq!(
            ordered_mirrors("huggingface", &manifest),
            vec!["https://huggingface.co", "https://hf-mirror.com"]
        );
        assert_eq!(
            ordered_mirrors("auto", &manifest),
            vec!["https://huggingface.co", "https://hf-mirror.com"]
        );
        assert_eq!(
            ordered_mirrors("auto", &[]),
            vec!["https://huggingface.co", "https://hf-mirror.com"]
        );
    }

    #[test]
    fn verify_sha256_matches_known_digest() {
        let root = scratch();
        let path = root.join("hello.txt");
        fs::write(&path, b"hello").unwrap();
        assert!(verify_sha256(
            &path,
            "2cf24dba5fb0a30e26e83b2ac5b9e29e1b161e5c1fa7425e73043362938b9824"
        ));
        assert!(!verify_sha256(&path, "deadbeef"));
        assert!(!verify_sha256(&root.join("missing.txt"), "abcd"));
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn offline_fallback_manifest_lists_flagship_models() {
        let snapshot = offline_fallback_manifest();
        assert!(snapshot.offline_fallback);
        assert_eq!(snapshot.repo_id, DEFAULT_HUB_REPO_ID);
        assert_eq!(snapshot.default_model, "v6-large-v3-pro");
        let ids: Vec<_> = snapshot.models.iter().map(|model| model.id.as_str()).collect();
        assert!(ids.contains(&"v6-large-v3-pro"));
        assert!(ids.contains(&"v5-turbo-fast"));
        let v6 = snapshot
            .models
            .iter()
            .find(|model| model.id == "v6-large-v3-pro")
            .unwrap();
        assert_eq!(v6.decoder_layers, 32);
        assert_eq!(v6.quantization, "int8_float16");
        assert_eq!(v6.size_mb, Some(1484.2));
        assert_eq!(v6.path_in_repo, "models/v6-large-v3-int8_fp16");
        assert!(!v6.files.is_empty());
        let joined = format!("{snapshot:?}");
        assert!(!joined.to_ascii_lowercase().contains("exp07"));
    }

    #[test]
    fn discovers_local_models_with_size_and_flagship_mapping() {
        let root = scratch();
        let v6 = root
            .join("v6")
            .join("exp13_v6_large_v3_grpo")
            .join("ct2_int8_fp16");
        let v5 = root
            .join("v5")
            .join("exp10_tech_overlap_sft")
            .join("ct2_int8_fp16");
        let soup = root.join("soup_demo_mix");
        touch_model(&v6, &vec![0u8; 256 * 1024]);
        touch_model(&v5, &vec![0u8; 128 * 1024]);
        touch_model(&soup, b"soup");
        fs::create_dir_all(root.join("a").join("b").join("c").join("d").join("e")).unwrap();
        fs::write(
            root.join("a")
                .join("b")
                .join("c")
                .join("d")
                .join("e")
                .join("model.bin"),
            b"too-deep",
        )
        .unwrap();
        touch_model(&root.join("a").join("b").join("c").join("ok_local"), b"ok");

        let result = discover_local_models(&root, &[], r"D:\missing-repo", "v6-large-v3-pro");
        let names: Vec<_> = result.models.iter().map(|model| model.name.as_str()).collect();
        assert!(names.contains(&"exp13_v6_large_v3_grpo"));
        assert!(names.contains(&"exp10_tech_overlap_sft"));
        assert!(names.contains(&"soup_demo_mix"));
        assert!(names.contains(&"ok_local"));
        assert!(!names.contains(&"e"));
        assert!(!names.iter().any(|name| name.contains("exp07")));

        let v6_model = result
            .models
            .iter()
            .find(|model| model.name == "exp13_v6_large_v3_grpo")
            .unwrap();
        assert_eq!(v6_model.tier, "pro");
        assert!(v6_model.recommended);
        assert!(v6_model.size_mb > 0.0);
        let v5_model = result
            .models
            .iter()
            .find(|model| model.name == "exp10_tech_overlap_sft")
            .unwrap();
        assert_eq!(v5_model.tier, "fast");
        let soup_model = result
            .models
            .iter()
            .find(|model| model.name == "soup_demo_mix")
            .unwrap();
        assert_eq!(soup_model.tier, "specialist");
        assert_eq!(result.models[0].tier, "pro");
        let _ = fs::remove_dir_all(root);
    }
}
