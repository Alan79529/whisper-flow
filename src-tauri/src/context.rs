use serde::Serialize;

pub const MAX_PROMPT_TOKENS: usize = 220;
const MAX_HOTWORD_TERMS: usize = 60;

const CHAT_APPS: &[&str] = &[
    "wechat",
    "weixin",
    "qq",
    "tim",
    "telegram",
    "discord",
    "slack",
    "dingtalk",
    "feishu",
    "lark",
    "whatsapp",
    "wxwork",
];

const TECH_APPS: &[&str] = &[
    "cursor",
    "code",
    "windowsterminal",
    "wt",
    "powershell",
    "pwsh",
    "cmd",
    "wezterm",
    "alacritty",
    "idea",
    "pycharm",
    "clion",
    "rustrover",
    "goland",
    "webstorm",
    "nvim",
    "neovim",
    "sublime",
    "obsidian",
    "kora",
    "antigravity",
    "mintty",
    "bash",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum AppContextKind {
    Tech,
    Chat,
    General,
}

#[derive(Debug, Clone, Serialize)]
pub struct ForegroundContext {
    pub app_name: String,
    pub window_title: String,
    pub kind: AppContextKind,
}

impl Default for ForegroundContext {
    fn default() -> Self {
        Self {
            app_name: String::new(),
            window_title: String::new(),
            kind: AppContextKind::General,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BudgetedPrompt {
    pub prompt: String,
    pub hotwords: String,
    pub token_estimate: usize,
}

pub fn classify_foreground_app(app_name: &str, window_title: &str) -> AppContextKind {
    if matches_any(app_name, CHAT_APPS) || matches_any(window_title, CHAT_APPS) {
        return AppContextKind::Chat;
    }
    if matches_any(app_name, TECH_APPS) || matches_any(window_title, TECH_APPS) {
        return AppContextKind::Tech;
    }
    AppContextKind::General
}

pub fn detect_foreground_context() -> ForegroundContext {
    match active_win_pos_rs::get_active_window() {
        Ok(window) => {
            let app_name = if window.app_name.trim().is_empty() {
                window
                    .process_path
                    .file_stem()
                    .map(|name| name.to_string_lossy().into_owned())
                    .unwrap_or_default()
            } else {
                window.app_name
            };
            let kind = classify_foreground_app(&app_name, &window.title);
            ForegroundContext {
                app_name,
                window_title: window.title,
                kind,
            }
        }
        Err(()) => ForegroundContext::default(),
    }
}

pub fn should_inject_glossary(app_aware_enabled: bool, kind: AppContextKind) -> bool {
    if !app_aware_enabled {
        return true;
    }
    kind != AppContextKind::Chat
}

pub fn estimate_tokens(text: &str) -> usize {
    let mut tokens = 0;
    let mut ascii_run = 0usize;
    for ch in text.chars() {
        if ch.is_ascii_alphanumeric() {
            ascii_run += 1;
            continue;
        }
        tokens += flush_ascii_run(&mut ascii_run);
        if ch.is_whitespace() {
            continue;
        }
        if is_cjk(ch) {
            tokens += 2;
        } else {
            tokens += 1;
        }
    }
    tokens + flush_ascii_run(&mut ascii_run)
}

pub fn build_budgeted_prompt(
    custom_prompt: &str,
    kora_terms: &[String],
    feedback_terms: &[String],
    max_tokens: usize,
) -> BudgetedPrompt {
    let mut ordered = split_prompt_terms(custom_prompt);
    ordered.extend(kora_terms.iter().cloned());
    ordered.extend(feedback_terms.iter().cloned());
    let unique = dedupe_terms(ordered);

    let mut packed = Vec::new();
    for term in unique {
        let mut candidate = packed.clone();
        candidate.push(term.clone());
        let prompt = candidate.join(", ");
        if estimate_tokens(&prompt) <= max_tokens {
            packed.push(term);
        }
    }

    let prompt = packed.join(", ");
    let token_estimate = estimate_tokens(&prompt);
    let hotwords = packed
        .iter()
        .take(MAX_HOTWORD_TERMS)
        .cloned()
        .collect::<Vec<_>>()
        .join(" ");
    BudgetedPrompt {
        prompt,
        hotwords,
        token_estimate,
    }
}

fn matches_any(haystack: &str, needles: &[&str]) -> bool {
    let normalized = normalize_match_text(haystack);
    if normalized.is_empty() {
        return false;
    }
    needles.iter().any(|needle| contains_token(&normalized, needle))
}

fn normalize_match_text(value: &str) -> String {
    value
        .trim()
        .trim_end_matches(".exe")
        .trim_end_matches(".EXE")
        .to_ascii_lowercase()
}

fn contains_token(haystack: &str, needle: &str) -> bool {
    if needle.len() <= 3 {
        haystack
            .split(|ch: char| !ch.is_ascii_alphanumeric())
            .any(|part| part == needle)
    } else {
        haystack.contains(needle)
    }
}

fn is_cjk(ch: char) -> bool {
    matches!(
        ch,
        '\u{3400}'..='\u{4DBF}'
            | '\u{4E00}'..='\u{9FFF}'
            | '\u{F900}'..='\u{FAFF}'
            | '\u{20000}'..='\u{2A6DF}'
    )
}

fn flush_ascii_run(ascii_run: &mut usize) -> usize {
    if *ascii_run == 0 {
        return 0;
    }
    let tokens = (*ascii_run).div_ceil(4).max(1);
    *ascii_run = 0;
    tokens
}

fn split_prompt_terms(raw: &str) -> Vec<String> {
    raw.split([',', '，', ';', '；', '\n', '\r'])
        .map(str::trim)
        .filter(|term| !term.is_empty())
        .map(ToString::to_string)
        .collect()
}

fn dedupe_terms(terms: Vec<String>) -> Vec<String> {
    let mut seen = std::collections::HashSet::new();
    let mut out = Vec::new();
    for term in terms {
        let key = normalize_term_key(&term);
        if key.is_empty() || !seen.insert(key) {
            continue;
        }
        out.push(term.trim().to_string());
    }
    out
}

fn normalize_term_key(term: &str) -> String {
    term.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_ascii_lowercase()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classifies_chat_and_tech_apps() {
        assert_eq!(
            classify_foreground_app("WeChat", "文件传输助手"),
            AppContextKind::Chat
        );
        assert_eq!(
            classify_foreground_app("QQ.exe", "QQ"),
            AppContextKind::Chat
        );
        assert_eq!(
            classify_foreground_app("Cursor", "whisper-flow"),
            AppContextKind::Tech
        );
        assert_eq!(
            classify_foreground_app("WindowsTerminal", "pwsh"),
            AppContextKind::Tech
        );
        assert_eq!(
            classify_foreground_app("chrome", "GitHub"),
            AppContextKind::General
        );
        assert_eq!(
            classify_foreground_app("unknown", "微信"),
            AppContextKind::General
        );
        assert_eq!(
            classify_foreground_app("explorer", "Weixin"),
            AppContextKind::Chat
        );
    }

    #[test]
    fn glossary_injection_skips_chat_when_app_aware() {
        assert!(should_inject_glossary(false, AppContextKind::Chat));
        assert!(should_inject_glossary(true, AppContextKind::Tech));
        assert!(should_inject_glossary(true, AppContextKind::General));
        assert!(!should_inject_glossary(true, AppContextKind::Chat));
    }

    #[test]
    fn token_estimate_counts_cjk_ascii_and_punct() {
        assert_eq!(estimate_tokens("MAPPO"), 2);
        assert_eq!(estimate_tokens("A"), 1);
        assert_eq!(estimate_tokens("你好"), 4);
        assert_eq!(estimate_tokens("MAPPO, MEC"), 4);
        assert_eq!(estimate_tokens("Knowledge Graph"), 5);
        assert!(estimate_tokens("凸优化") >= 6);
    }

    #[test]
    fn budgeted_prompt_dedupes_and_respects_token_cap() {
        let custom = "Multi-UAV, Knowledge Graph, MAPPO";
        let kora = vec!["mappo".into(), "MEC".into(), "凸优化".into()];
        let feedback = vec!["MEC".into(), "GRPO".into()];
        let budgeted = build_budgeted_prompt(custom, &kora, &feedback, MAX_PROMPT_TOKENS);
        assert!(budgeted.prompt.contains("Multi-UAV"));
        assert!(budgeted.prompt.contains("Knowledge Graph"));
        assert!(budgeted.prompt.contains("MAPPO"));
        assert!(budgeted.prompt.contains("MEC"));
        assert_eq!(
            budgeted
                .prompt
                .split(',')
                .filter(|term| term.trim().eq_ignore_ascii_case("mappo"))
                .count(),
            1
        );
        assert!(budgeted.token_estimate <= MAX_PROMPT_TOKENS);
        assert!(budgeted.hotwords.contains("Multi-UAV"));
        assert!(budgeted.hotwords.split_whitespace().count() <= 60);

        let tiny = build_budgeted_prompt("AAAA, BBBB, CCCC, DDDD", &[], &[], 3);
        assert!(tiny.token_estimate <= 3);
        assert!(!tiny.prompt.is_empty());
    }

    #[test]
    fn detect_foreground_context_never_panics() {
        let ctx = detect_foreground_context();
        let _ = classify_foreground_app(&ctx.app_name, &ctx.window_title);
    }
}
