#![forbid(unsafe_code)]

use std::collections::BTreeMap;
use std::fs;
use std::path::PathBuf;
use std::process::Command;

use sha2::{Digest, Sha256};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

use whisper_flow_lib::config::{AppSettings, Paths};
use whisper_flow_lib::doctor::{
    format_report_text, run_doctor_with_probes, sanitize_proxy_value, DoctorOptions, DoctorProbes,
    DoctorReport, DoctorStatus, MicProbeError, MicProbeInfo,
};
use whisper_flow_lib::models::{GpuInfo, HubFileSpec, HubModelCard};

fn scratch_dir(prefix: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("{prefix}-{}", uuid::Uuid::new_v4()));
    fs::create_dir_all(&dir).unwrap();
    dir
}

fn sha256_hex(bytes: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    format!("{:x}", hasher.finalize())
}

async fn spawn_mock_http(status: u16, body: &'static str) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        for _ in 0..4 {
            let Ok((mut stream, _)) = listener.accept().await else {
                break;
            };
            let mut buf = [0u8; 2048];
            let _ = stream.read(&mut buf).await;
            let response = format!(
                "HTTP/1.1 {status} OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
            let _ = stream.write_all(response.as_bytes()).await;
            let _ = stream.shutdown().await;
        }
    });
    format!("http://{addr}")
}

fn test_manifest_card(id: &str, model_bytes: &[u8], cfg_bytes: &[u8]) -> HubModelCard {
    HubModelCard {
        id: id.into(),
        display_name: "Test Flagship Model".into(),
        tier: "pro".into(),
        base_model: "openai/whisper-large-v3".into(),
        decoder_layers: 32,
        quantization: "int8_float16".into(),
        path_in_repo: format!("models/{id}"),
        min_vram_gb: 3.0,
        recommended_vram_gb: 6.0,
        size_mb: Some(1.0),
        notes: "test".into(),
        files: vec![
            HubFileSpec {
                name: "model.bin".into(),
                size_bytes: model_bytes.len() as u64,
                sha256: sha256_hex(model_bytes),
            },
            HubFileSpec {
                name: "config.json".into(),
                size_bytes: cfg_bytes.len() as u64,
                sha256: sha256_hex(cfg_bytes),
            },
        ],
        installed: true,
        local_path: None,
        recommended: true,
        active: true,
    }
}

#[test]
fn sanitize_proxy_value_redacts_credentials_and_malformed_urls_fail_closed() {
    assert_eq!(
        sanitize_proxy_value("http://alice:super-secret@127.0.0.1:7897"),
        "http://***@127.0.0.1:7897"
    );
    // Malformed passwords with `/`, `#`, `?`, or path/query containing `@` must all fail closed.
    assert_eq!(sanitize_proxy_value("http://alice:p/ass@127.0.0.1:7897"), "***");
    assert_eq!(
        sanitize_proxy_value("http://alice:p#ss@127.0.0.1:7897"),
        "***"
    );
    assert_eq!(
        sanitize_proxy_value("http://alice:p?ss@127.0.0.1:7897?token=secret#frag"),
        "***"
    );
    assert_eq!(
        sanitize_proxy_value("http://127.0.0.1:7897/path@SECRET"),
        "http://***"
    );
    assert_eq!(
        sanitize_proxy_value("http://127.0.0.1:7897/path@secret.com"),
        "http://***"
    );
    assert_eq!(
        sanitize_proxy_value("http://127.0.0.1:7897/?email=a@b.com&token=SECRET"),
        "http://***"
    );
    assert_eq!(
        sanitize_proxy_value("alice:secret@http://127.0.0.1:7897"),
        "***"
    );
    assert_eq!(
        sanitize_proxy_value("http://user:pass@host&token=SECRET"),
        "http://***"
    );
    assert_eq!(
        sanitize_proxy_value("socks5://tok123@proxy.example.com:1080/path?token=xyz#frag"),
        "socks5://***@proxy.example.com:1080"
    );
    assert_eq!(
        sanitize_proxy_value("user:pass@10.0.0.1:3128"),
        "***@10.0.0.1:3128"
    );
    assert_eq!(sanitize_proxy_value("http://alice:notaport/foo"), "***");
    assert_eq!(
        sanitize_proxy_value("http://127.0.0.1:7897"),
        "http://127.0.0.1:7897"
    );
    assert_eq!(sanitize_proxy_value("http://[::1]:7897"), "http://[::1]:7897");

    for raw in [
        "alice:secret@http://127.0.0.1:7897",
        "http://127.0.0.1:7897/path@SECRET",
        "http://127.0.0.1:7897/path@secret.com",
        "http://127.0.0.1:7897/?email=a@b.com&token=SECRET",
        "http://user:pass@host&token=SECRET",
        "http://alice:p/ass@127.0.0.1:7897",
        "http://alice:p#ss@127.0.0.1:7897",
        "http://alice:p?ss@127.0.0.1:7897?token=secret",
    ] {
        let sanitized = sanitize_proxy_value(raw);
        assert!(!sanitized.contains("secret"), "leaked secret for {raw}: {sanitized}");
        assert!(!sanitized.contains("SECRET"), "leaked SECRET for {raw}: {sanitized}");
        assert!(!sanitized.contains("alice"), "leaked alice for {raw}: {sanitized}");
        assert!(!sanitized.contains("pass"), "leaked pass for {raw}: {sanitized}");
    }
}

#[tokio::test]
async fn doctor_all_checks_pass_with_mocked_asr_kora_and_valid_model_sha256() {
    let root = scratch_dir("wf-doc-pass");
    let model_dir = root.join("models").join("v6-large-v3-pro");
    fs::create_dir_all(&model_dir).unwrap();
    let model_bytes = b"valid-ct2-weights-payload";
    let cfg_bytes = br#"{"model":"v6"}"#;
    fs::write(model_dir.join("model.bin"), model_bytes).unwrap();
    fs::write(model_dir.join("config.json"), cfg_bytes).unwrap();

    let asr_url = spawn_mock_http(
        200,
        r#"{"loaded":true,"model":"v6-large-v3-pro","device":"cuda","vram_mb":2048.0}"#,
    )
    .await;
    let kora_url = spawn_mock_http(200, r#"{"domain_glossary":["MAPPO","MEC"]}"#).await;

    let mut env_map = BTreeMap::new();
    env_map.insert(
        "HTTP_PROXY".into(),
        "http://bob:hunter2@127.0.0.1:7897".into(),
    );
    env_map.insert("NO_PROXY".into(), "127.0.0.1,localhost".into());

    let settings = AppSettings {
        locale: "en".into(),
        asr_mode: "external".into(),
        asr_server_url: asr_url,
        kora_server_url: kora_url,
        model_path: model_dir.to_string_lossy().into_owned(),
        ..AppSettings::default()
    };
    let paths = Paths::from_root(root.clone());
    let probes = DoctorProbes {
        mic_override: Some(Ok(MicProbeInfo {
            name: "Studio USB Mic".into(),
            sample_rate: 48_000,
            channels: 1,
        })),
        gpu_override: Some(GpuInfo {
            available: true,
            name: Some("NVIDIA Test GPU".into()),
            vram_mb: Some(8192),
            recommended_model_id: "v6-large-v3-pro".into(),
        }),
        env_override: Some(env_map),
        manifest_override: Some(vec![test_manifest_card(
            "v6-large-v3-pro",
            model_bytes,
            cfg_bytes,
        )]),
        extra_model_roots: Some(vec![]),
    };

    let report = run_doctor_with_probes(&settings, &paths, DoctorOptions::default(), probes).await;
    assert_eq!(report.overall, DoctorStatus::Pass);
    assert_eq!(report.exit_code(), 0);
    assert_eq!(report.pass_count, 6);
    assert_eq!(report.warn_count, 0);
    assert_eq!(report.fail_count, 0);

    let ids: Vec<&str> = report.checks.iter().map(|c| c.id.as_str()).collect();
    assert_eq!(
        ids,
        vec![
            "microphone",
            "proxy_port",
            "gpu_vram",
            "model_integrity",
            "asr_kora_health",
            "storage_health",
        ]
    );

    let json = serde_json::to_string(&report).unwrap();
    let text = format_report_text(&report);
    assert!(!json.contains("hunter2"), "proxy password leaked in JSON");
    assert!(!json.contains("bob:"), "proxy user leaked in JSON");
    assert!(!text.contains("hunter2"), "proxy password leaked in text");
    assert!(json.contains("http://***@127.0.0.1:7897"));
    assert!(text.contains("Kora connected"));

    let _ = fs::remove_dir_all(root);
}

#[tokio::test]
async fn doctor_detects_corrupted_model_sha256_and_supports_skip_sha256() {
    let root = scratch_dir("wf-doc-sha");
    let model_dir = root.join("models").join("v6-large-v3-pro");
    fs::create_dir_all(&model_dir).unwrap();
    let expected_bytes = b"expected-weights";
    let cfg_bytes = br#"{"model":"v6"}"#;
    fs::write(model_dir.join("model.bin"), b"corrupted-weights").unwrap();
    fs::write(model_dir.join("config.json"), cfg_bytes).unwrap();

    let asr_url = spawn_mock_http(503, r#"{"loaded":false}"#).await;

    let settings = AppSettings {
        locale: "zh-CN".into(),
        asr_mode: "external".into(),
        asr_server_url: asr_url,
        kora_server_url: "http://127.0.0.1:1".into(),
        model_path: model_dir.to_string_lossy().into_owned(),
        ..AppSettings::default()
    };
    let paths = Paths::from_root(root.clone());
    let base_probes = DoctorProbes {
        mic_override: Some(Ok(MicProbeInfo {
            name: "Mic".into(),
            sample_rate: 16_000,
            channels: 1,
        })),
        gpu_override: Some(GpuInfo {
            available: false,
            name: None,
            vram_mb: None,
            recommended_model_id: "v5-turbo-fast".into(),
        }),
        env_override: Some(BTreeMap::from([(
            "HTTPS_PROXY".into(),
            "http://secretuser:secretpass@127.0.0.1:7897".into(),
        )])),
        manifest_override: Some(vec![test_manifest_card(
            "v6-large-v3-pro",
            expected_bytes,
            cfg_bytes,
        )]),
        extra_model_roots: Some(vec![]),
    };

    let strict = run_doctor_with_probes(
        &settings,
        &paths,
        DoctorOptions {
            skip_sha256: false,
            locale_override: None,
        },
        base_probes.clone(),
    )
    .await;
    assert_eq!(strict.overall, DoctorStatus::Fail);
    assert_eq!(strict.exit_code(), 1);
    let model_check = strict
        .checks
        .iter()
        .find(|c| c.id == "model_integrity")
        .unwrap();
    assert_eq!(model_check.status, DoctorStatus::Fail);
    assert!(model_check.summary.contains("SHA256"));

    let proxy_check = strict
        .checks
        .iter()
        .find(|c| c.id == "proxy_port")
        .unwrap();
    assert_eq!(proxy_check.status, DoctorStatus::Warn);
    assert!(!proxy_check.summary.contains("secretpass"));
    assert!(!proxy_check.summary.contains("secretuser"));

    let fast = run_doctor_with_probes(
        &settings,
        &paths,
        DoctorOptions {
            skip_sha256: true,
            locale_override: None,
        },
        base_probes.clone(),
    )
    .await;
    let fast_model = fast
        .checks
        .iter()
        .find(|c| c.id == "model_integrity")
        .unwrap();
    assert_eq!(fast_model.status, DoctorStatus::Pass);
    assert_eq!(fast.fail_count, 0);
    assert_eq!(fast.exit_code(), 0);

    // Even in --skip-sha256 fast mode, missing required manifest files must still fail.
    fs::remove_file(model_dir.join("config.json")).unwrap();
    let fast_missing = run_doctor_with_probes(
        &settings,
        &paths,
        DoctorOptions {
            skip_sha256: true,
            locale_override: None,
        },
        base_probes,
    )
    .await;
    let missing_check = fast_missing
        .checks
        .iter()
        .find(|c| c.id == "model_integrity")
        .unwrap();
    assert_eq!(missing_check.status, DoctorStatus::Fail);
    assert!(missing_check.summary.contains("config.json"));

    let _ = fs::remove_dir_all(root);
}

#[tokio::test]
async fn doctor_flags_schema_invalid_settings_and_history_json() {
    let root = scratch_dir("wf-doc-schema");
    let paths = Paths::from_root(root.clone());
    // Valid JSON syntax, but invalid AppSettings and Vec<HistoryItem> schemas.
    fs::write(paths.settings_file(), r#"{"port":"18000"}"#).unwrap();
    fs::write(paths.history_file(), r#"{"not":"an-array"}"#).unwrap();

    let settings = AppSettings {
        locale: "en".into(),
        asr_mode: "managed".into(),
        model_path: String::new(),
        kora_server_url: "http://127.0.0.1:1".into(),
        ..AppSettings::default()
    };
    let probes = DoctorProbes {
        mic_override: Some(Ok(MicProbeInfo {
            name: "Mic".into(),
            sample_rate: 16_000,
            channels: 1,
        })),
        gpu_override: Some(GpuInfo {
            available: false,
            name: None,
            vram_mb: None,
            recommended_model_id: "v5-turbo-fast".into(),
        }),
        env_override: Some(BTreeMap::from([
            ("HTTP_PROXY".into(), "http://127.0.0.1:7897".into()),
            ("NO_PROXY".into(), "127.0.0.0/8,localhost:18000".into()),
        ])),
        manifest_override: Some(vec![]),
        extra_model_roots: Some(vec![]),
    };

    let report = run_doctor_with_probes(&settings, &paths, DoctorOptions::default(), probes).await;
    let storage = report
        .checks
        .iter()
        .find(|c| c.id == "storage_health")
        .unwrap();
    assert_eq!(storage.status, DoctorStatus::Warn);
    assert!(storage.summary.contains("settings.json"));
    assert!(storage.summary.contains("history.json"));

    let proxy = report
        .checks
        .iter()
        .find(|c| c.id == "proxy_port")
        .unwrap();
    assert_eq!(proxy.status, DoctorStatus::Pass);

    let _ = fs::remove_dir_all(root);
}

#[tokio::test]
async fn doctor_reports_missing_microphone_and_corrupt_settings_json() {
    let root = scratch_dir("wf-doc-fail");
    let paths = Paths::from_root(root.clone());
    fs::write(paths.settings_file(), "{not-valid-json").unwrap();

    let settings = AppSettings {
        locale: "en".into(),
        asr_mode: "managed".into(),
        model_path: String::new(),
        kora_server_url: "http://127.0.0.1:1".into(),
        ..AppSettings::default()
    };
    let probes = DoctorProbes {
        mic_override: Some(Err(MicProbeError::NoInputDevice)),
        gpu_override: Some(GpuInfo {
            available: false,
            name: None,
            vram_mb: None,
            recommended_model_id: "v5-turbo-fast".into(),
        }),
        env_override: Some(BTreeMap::new()),
        manifest_override: Some(vec![]),
        extra_model_roots: Some(vec![]),
    };

    let report = run_doctor_with_probes(&settings, &paths, DoctorOptions::default(), probes).await;
    assert_eq!(report.overall, DoctorStatus::Fail);
    assert_eq!(report.exit_code(), 1);
    assert_eq!(
        report
            .checks
            .iter()
            .find(|c| c.id == "microphone")
            .unwrap()
            .status,
        DoctorStatus::Fail
    );
    assert_eq!(
        report
            .checks
            .iter()
            .find(|c| c.id == "storage_health")
            .unwrap()
            .status,
        DoctorStatus::Warn
    );

    let _ = fs::remove_dir_all(root);
}

#[test]
fn doctor_cli_binary_outputs_valid_json_schema_and_sanitizes_proxy() {
    let bin = env!("CARGO_BIN_EXE_whisper-flow-doctor");
    let temp_app = scratch_dir("wf-doc-cli");
    let output = Command::new(bin)
        .args(["--json", "--locale", "en", "--skip-sha256"])
        .env("LOCALAPPDATA", &temp_app)
        .env("HTTP_PROXY", "http://cliuser:clipass@127.0.0.1:7897")
        .env("NO_PROXY", "127.0.0.1,localhost")
        .output()
        .expect("whisper-flow-doctor binary should execute");

    let stdout = String::from_utf8(output.stdout).expect("stdout must be UTF-8");
    assert!(
        !stdout.contains("clipass") && !stdout.contains("cliuser"),
        "CLI JSON output leaked proxy credentials"
    );

    let report: DoctorReport =
        serde_json::from_str(&stdout).expect("CLI --json stdout must parse as DoctorReport");
    assert_eq!(report.locale, "en");
    assert_eq!(report.checks.len(), 6);
    assert_eq!(
        output.status.code(),
        Some(report.exit_code()),
        "CLI exit code must match report.exit_code()"
    );

    let _ = fs::remove_dir_all(temp_app);
}

#[test]
fn doctor_cli_binary_handles_help_and_invalid_arguments() {
    let bin = env!("CARGO_BIN_EXE_whisper-flow-doctor");

    let help = Command::new(bin)
        .arg("--help")
        .output()
        .expect("help should run");
    assert_eq!(help.status.code(), Some(0));
    let help_out = String::from_utf8(help.stdout).unwrap();
    assert!(help_out.contains("whisper-flow-doctor"));
    assert!(help_out.contains("--skip-sha256"));

    let bad_flag = Command::new(bin)
        .arg("--unknown-flag")
        .output()
        .expect("unknown flag should run");
    assert_eq!(bad_flag.status.code(), Some(2));

    let bad_locale = Command::new(bin)
        .args(["--locale", "fr-FR"])
        .output()
        .expect("bad locale should run");
    assert_eq!(bad_locale.status.code(), Some(2));
}
