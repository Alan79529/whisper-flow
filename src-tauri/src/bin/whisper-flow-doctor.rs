#![forbid(unsafe_code)]

use std::process::ExitCode;

use whisper_flow_lib::config::{self, AppSettings};
use whisper_flow_lib::doctor::{self, DoctorOptions};

struct CliArgs {
    json: bool,
    skip_sha256: bool,
    locale: Option<String>,
    help: bool,
}

fn parse_args<I: IntoIterator<Item = String>>(iter: I) -> Result<CliArgs, String> {
    let mut args = CliArgs {
        json: false,
        skip_sha256: false,
        locale: None,
        help: false,
    };
    let mut it = iter.into_iter();
    while let Some(arg) = it.next() {
        match arg.as_str() {
            "--json" => args.json = true,
            "--skip-sha256" => args.skip_sha256 = true,
            "-h" | "--help" => args.help = true,
            "--locale" => {
                let value = it
                    .next()
                    .ok_or_else(|| "missing value after --locale (expected zh-CN or en)".to_string())?;
                args.locale = Some(parse_locale_arg(&value)?);
            }
            other if other.starts_with("--locale=") => {
                let value = &other["--locale=".len()..];
                args.locale = Some(parse_locale_arg(value)?);
            }
            unknown => {
                return Err(format!("unknown argument: {unknown}"));
            }
        }
    }
    Ok(args)
}

fn parse_locale_arg(raw: &str) -> Result<String, String> {
    let trimmed = raw.trim();
    if trimmed.eq_ignore_ascii_case("zh-cn") || trimmed.eq_ignore_ascii_case("zh") {
        Ok("zh-CN".into())
    } else if trimmed.eq_ignore_ascii_case("en") || trimmed.eq_ignore_ascii_case("en-us") {
        Ok("en".into())
    } else {
        Err(format!(
            "unsupported locale '{trimmed}' (expected zh-CN or en)"
        ))
    }
}

fn print_help() {
    println!(
        "whisper-flow-doctor {}\n\nUsage:\n  whisper-flow-doctor [--json] [--locale zh-CN|en] [--skip-sha256]\n\nOptions:\n  --json               Print structured JSON report to stdout\n  --locale <zh-CN|en>  Override output locale\n  --skip-sha256        Skip SHA256 verification on local model weights\n  -h, --help           Show this help message",
        env!("CARGO_PKG_VERSION")
    );
}

fn main() -> ExitCode {
    let cli = match parse_args(std::env::args().skip(1)) {
        Ok(parsed) => parsed,
        Err(error) => {
            eprintln!("error: {error}");
            eprintln!("Run with --help for usage.");
            return ExitCode::from(2);
        }
    };

    if cli.help {
        print_help();
        return ExitCode::SUCCESS;
    }

    let paths = config::default_paths();
    let settings = AppSettings::load(&paths);
    let runtime = match tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
    {
        Ok(rt) => rt,
        Err(error) => {
            eprintln!("error: could not initialize async runtime: {error}");
            return ExitCode::from(1);
        }
    };

    let report = runtime.block_on(doctor::run_doctor(
        &settings,
        &paths,
        DoctorOptions {
            skip_sha256: cli.skip_sha256,
            locale_override: cli.locale,
        },
    ));

    if cli.json {
        match serde_json::to_string_pretty(&report) {
            Ok(json) => println!("{json}"),
            Err(error) => {
                eprintln!("error: could not serialize doctor report: {error}");
                return ExitCode::from(1);
            }
        }
    } else {
        println!("{}", doctor::format_report_text(&report));
    }

    ExitCode::from(u8::try_from(report.exit_code()).unwrap_or(1))
}
