#![forbid(unsafe_code)]

//! Mechanical repo contracts: Tauri command parity, rules-matrix integrity,
//! local markdown links, and safety/hygiene invariants.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

fn manifest_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

fn repo_root() -> PathBuf {
    manifest_dir()
        .parent()
        .expect("src-tauri must have a parent repo root")
        .to_path_buf()
}

fn read_to_string(path: &Path) -> String {
    fs::read_to_string(path).unwrap_or_else(|err| {
        panic!("failed to read {}: {err}", path.display());
    })
}

fn strip_rust_comments(source: &str) -> String {
    strip_comments(source, CommentStyle::Rust)
}

fn strip_ts_comments(source: &str) -> String {
    strip_comments(source, CommentStyle::TypeScript)
}

#[derive(Clone, Copy)]
enum CommentStyle {
    Rust,
    TypeScript,
}

fn rust_char_literal_end(chars: &[char], i: usize) -> Option<usize> {
    if chars.get(i) != Some(&'\'') {
        return None;
    }
    let mut j = i + 1;
    if chars.get(j) == Some(&'\\') {
        j += 1;
        if chars.get(j) == Some(&'u') && chars.get(j + 1) == Some(&'{') {
            j += 2;
            while j < chars.len() && chars[j] != '}' {
                j += 1;
            }
            j += 1;
        } else {
            j += 1;
        }
    } else {
        j += 1;
    }
    if chars.get(j) == Some(&'\'') {
        Some(j + 1)
    } else {
        None
    }
}

fn copy_quoted(chars: &[char], mut i: usize, quote: char, out: &mut String) -> usize {
    out.push(quote);
    i += 1;
    while i < chars.len() {
        let current = chars[i];
        out.push(current);
        i += 1;
        if current == '\\' && i < chars.len() {
            out.push(chars[i]);
            i += 1;
            continue;
        }
        if current == quote {
            break;
        }
    }
    i
}

fn strip_comments(source: &str, style: CommentStyle) -> String {
    let chars: Vec<char> = source.chars().collect();
    let mut out = String::with_capacity(source.len());
    let mut i = 0;
    while i < chars.len() {
        let ch = chars[i];
        if ch == '"' || (matches!(style, CommentStyle::TypeScript) && (ch == '\'' || ch == '`')) {
            i = copy_quoted(&chars, i, ch, &mut out);
            continue;
        }
        if ch == '\'' && matches!(style, CommentStyle::Rust) {
            if let Some(end) = rust_char_literal_end(&chars, i) {
                out.extend(chars[i..end].iter());
                i = end;
            } else {
                out.push(ch);
                i += 1;
            }
            continue;
        }
        if ch == '/' && i + 1 < chars.len() {
            let next = chars[i + 1];
            if next == '/' {
                i += 2;
                while i < chars.len() && chars[i] != '\n' {
                    i += 1;
                }
                continue;
            }
            if next == '*' {
                i += 2;
                while i + 1 < chars.len() && !(chars[i] == '*' && chars[i + 1] == '/') {
                    if chars[i] == '\n' {
                        out.push('\n');
                    }
                    i += 1;
                }
                i = (i + 2).min(chars.len());
                continue;
            }
        }
        out.push(ch);
        i += 1;
    }
    out
}

fn skip_ws(chars: &[char], mut i: usize) -> usize {
    while i < chars.len() && chars[i].is_whitespace() {
        i += 1;
    }
    i
}

fn starts_with_at(chars: &[char], i: usize, needle: &str) -> bool {
    let needle: Vec<char> = needle.chars().collect();
    chars.get(i..i + needle.len()) == Some(needle.as_slice())
}

fn is_ident_char(ch: char) -> bool {
    ch.is_ascii_alphanumeric() || ch == '_'
}

fn parse_ident(chars: &[char], mut i: usize) -> Option<(String, usize)> {
    if i >= chars.len() || !(chars[i].is_ascii_alphabetic() || chars[i] == '_') {
        return None;
    }
    let start = i;
    i += 1;
    while i < chars.len() && is_ident_char(chars[i]) {
        i += 1;
    }
    Some((chars[start..i].iter().collect(), i))
}

fn skip_balanced(chars: &[char], mut i: usize, open: char, close: char) -> usize {
    assert_eq!(chars.get(i), Some(&open), "expected '{open}'");
    let mut depth = 0;
    let mut in_string: Option<char> = None;
    while i < chars.len() {
        let ch = chars[i];
        if let Some(quote) = in_string {
            if ch == '\\' {
                i = (i + 2).min(chars.len());
                continue;
            }
            if ch == quote {
                in_string = None;
            }
            i += 1;
            continue;
        }
        if ch == '"' {
            in_string = Some(ch);
            i += 1;
            continue;
        }
        if ch == '\'' {
            if let Some(end) = rust_char_literal_end(chars, i) {
                i = end;
                continue;
            }
            i += 1;
            continue;
        }
        if ch == open {
            depth += 1;
        } else if ch == close {
            depth -= 1;
            if depth == 0 {
                return i + 1;
            }
        }
        i += 1;
    }
    panic!("unbalanced '{open}{close}' while scanning source");
}

fn split_top_level(source: &str, delimiter: char) -> Vec<String> {
    let chars: Vec<char> = source.chars().collect();
    let mut parts = Vec::new();
    let mut current = String::new();
    let mut angle: i32 = 0;
    let mut paren: i32 = 0;
    let mut bracket: i32 = 0;
    let mut brace: i32 = 0;
    let mut in_string: Option<char> = None;
    let mut i = 0;
    while i < chars.len() {
        let ch = chars[i];
        if let Some(quote) = in_string {
            current.push(ch);
            if ch == '\\' && i + 1 < chars.len() {
                current.push(chars[i + 1]);
                i += 2;
                continue;
            }
            if ch == quote {
                in_string = None;
            }
            i += 1;
            continue;
        }
        match ch {
            '"' => {
                in_string = Some(ch);
                current.push(ch);
            }
            '\'' => {
                if let Some(end) = rust_char_literal_end(&chars, i) {
                    current.extend(chars[i..end].iter());
                    i = end;
                    continue;
                }
                current.push(ch);
            }
            '<' => {
                angle += 1;
                current.push(ch);
            }
            '>' => {
                angle = angle.saturating_sub(1);
                current.push(ch);
            }
            '(' => {
                paren += 1;
                current.push(ch);
            }
            ')' => {
                paren = paren.saturating_sub(1);
                current.push(ch);
            }
            '[' => {
                bracket += 1;
                current.push(ch);
            }
            ']' => {
                bracket = bracket.saturating_sub(1);
                current.push(ch);
            }
            '{' => {
                brace += 1;
                current.push(ch);
            }
            '}' => {
                brace = brace.saturating_sub(1);
                current.push(ch);
            }
            _ if ch == delimiter && angle == 0 && paren == 0 && bracket == 0 && brace == 0 => {
                parts.push(current.trim().to_string());
                current.clear();
            }
            _ => current.push(ch),
        }
        i += 1;
    }
    let tail = current.trim();
    if !tail.is_empty() {
        parts.push(tail.to_string());
    }
    parts
}

fn snake_to_camel(name: &str) -> String {
    let mut out = String::new();
    let mut upper_next = false;
    for ch in name.chars() {
        if ch == '_' {
            upper_next = true;
            continue;
        }
        if upper_next {
            out.extend(ch.to_uppercase());
            upper_next = false;
        } else {
            out.push(ch);
        }
    }
    out
}

fn strip_type_prefix(ty: &str) -> &str {
    let mut rest = ty.trim();
    loop {
        if let Some(after_amp) = rest.strip_prefix('&') {
            rest = after_amp.trim();
            if let Some(after_mut) = rest.strip_prefix("mut") {
                if after_mut.chars().next().is_none_or(char::is_whitespace) {
                    rest = after_mut.trim();
                    continue;
                }
            }
            continue;
        }
        break;
    }
    rest
}

fn is_injected_param(ty: &str) -> bool {
    let ty = strip_type_prefix(ty);
    ty.starts_with("AppHandle")
        || ty.starts_with("State<")
        || ty.starts_with("Window")
        || ty.starts_with("WebviewWindow")
}

fn parse_generate_handler(lib_rs: &str) -> Vec<String> {
    let marker = "tauri::generate_handler![";
    let start = lib_rs
        .find(marker)
        .unwrap_or_else(|| panic!("missing {marker} in src-tauri/src/lib.rs"));
    let after = &lib_rs[start + marker.len()..];
    let end = after
        .find(']')
        .unwrap_or_else(|| panic!("unterminated generate_handler![] in src-tauri/src/lib.rs"));
    split_top_level(&after[..end], ',')
        .into_iter()
        .filter(|name| !name.is_empty())
        .collect()
}

#[derive(Debug, Clone)]
struct RustCommand {
    wire_keys: BTreeSet<String>,
}

fn parse_rust_commands(lib_rs: &str) -> BTreeMap<String, RustCommand> {
    let chars: Vec<char> = lib_rs.chars().collect();
    let mut commands = BTreeMap::new();
    let mut i = 0;
    while i < chars.len() {
        if !starts_with_at(&chars, i, "#[tauri::command") {
            i += 1;
            continue;
        }
        i += "#[tauri::command".len();
        let mut rename_snake = false;
        if chars.get(i) == Some(&'(') {
            let attr_end = skip_balanced(&chars, i, '(', ')');
            let attr: String = chars[i..attr_end].iter().collect();
            rename_snake = attr.contains("rename_all") && attr.contains("snake_case");
            i = attr_end;
        }
        assert_eq!(
            chars.get(i),
            Some(&']'),
            "malformed #[tauri::command] attribute"
        );
        i += 1;
        i = skip_ws(&chars, i);
        if starts_with_at(&chars, i, "pub")
            && chars
                .get(i + 3)
                .is_none_or(|ch| !is_ident_char(*ch))
        {
            i = skip_ws(&chars, i + 3);
        }
        if starts_with_at(&chars, i, "async")
            && chars
                .get(i + 5)
                .is_none_or(|ch| !is_ident_char(*ch))
        {
            i = skip_ws(&chars, i + 5);
        }
        assert!(
            starts_with_at(&chars, i, "fn"),
            "expected fn after #[tauri::command]"
        );
        i = skip_ws(&chars, i + 2);
        let (name, next) = parse_ident(&chars, i).expect("command fn name");
        i = skip_ws(&chars, next);
        assert_eq!(chars.get(i), Some(&'('), "expected '(' after command {name}");
        let params_end = skip_balanced(&chars, i, '(', ')');
        let params_src: String = chars[i + 1..params_end - 1].iter().collect();
        let mut wire_keys = BTreeSet::new();
        for param in split_top_level(&params_src, ',') {
            if param.is_empty() {
                continue;
            }
            let colon = split_param_name_type(&param);
            let (raw_name, ty) = colon.unwrap_or_else(|| panic!("malformed command param: {param}"));
            let param_name = raw_name
                .trim()
                .trim_start_matches("mut ")
                .trim()
                .to_string();
            if is_injected_param(&ty) {
                continue;
            }
            if param_name.contains('_') {
                assert!(
                    rename_snake,
                    "command {name} has multi-word param {param_name} without rename_all = \"snake_case\""
                );
            }
            let wire = if rename_snake {
                param_name
            } else {
                snake_to_camel(&param_name)
            };
            wire_keys.insert(wire);
        }
        assert!(
            commands
                .insert(name.clone(), RustCommand { wire_keys })
                .is_none(),
            "duplicate #[tauri::command] definition for {name}"
        );
        i = params_end;
    }
    commands
}

fn split_param_name_type(param: &str) -> Option<(String, String)> {
    let chars: Vec<char> = param.chars().collect();
    let mut angle: i32 = 0;
    let mut i = 0;
    while i < chars.len() {
        match chars[i] {
            '<' => angle += 1,
            '>' => angle = angle.saturating_sub(1),
            ':' if angle == 0 => {
                let name: String = chars[..i].iter().collect();
                let ty: String = chars[i + 1..].iter().collect();
                return Some((name, ty));
            }
            _ => {}
        }
        i += 1;
    }
    None
}

fn skip_js_generic(chars: &[char], mut i: usize) -> usize {
    i = skip_ws(chars, i);
    if chars.get(i) != Some(&'<') {
        return i;
    }
    let mut depth = 0;
    while i < chars.len() {
        match chars[i] {
            '<' => depth += 1,
            '>' => {
                depth -= 1;
                if depth == 0 {
                    return i + 1;
                }
            }
            _ => {}
        }
        i += 1;
    }
    panic!("unterminated TypeScript generic");
}

fn parse_js_string(chars: &[char], mut i: usize) -> Option<(String, usize)> {
    let quote = *chars.get(i)?;
    if quote != '"' && quote != '\'' {
        return None;
    }
    i += 1;
    let mut out = String::new();
    while i < chars.len() {
        let ch = chars[i];
        if ch == '\\' && i + 1 < chars.len() {
            out.push(chars[i + 1]);
            i += 2;
            continue;
        }
        if ch == quote {
            return Some((out, i + 1));
        }
        out.push(ch);
        i += 1;
    }
    panic!("unterminated JS string literal");
}

fn parse_js_object_keys(chars: &[char], mut i: usize) -> (BTreeSet<String>, usize) {
    assert_eq!(chars.get(i), Some(&'{'), "expected JS object literal");
    i += 1;
    let mut keys = BTreeSet::new();
    loop {
        i = skip_ws(chars, i);
        if chars.get(i) == Some(&'}') {
            return (keys, i + 1);
        }
        if starts_with_at(chars, i, "...") {
            panic!("unexpected spread in invoke argument object");
        }
        let key = if chars.get(i) == Some(&'"') || chars.get(i) == Some(&'\'') {
            let (key, next) = parse_js_string(chars, i).expect("quoted object key");
            i = next;
            key
        } else {
            let (key, next) = parse_ident(chars, i).unwrap_or_else(|| {
                panic!("expected object key at invoke argument");
            });
            i = next;
            key
        };
        keys.insert(key);
        i = skip_ws(chars, i);
        if chars.get(i) == Some(&':') {
            i += 1;
            i = skip_js_value(chars, i);
            i = skip_ws(chars, i);
        }
        match chars.get(i) {
            Some(&',') => {
                i += 1;
            }
            Some(&'}') => return (keys, i + 1),
            other => panic!("unexpected token in invoke object: {other:?}"),
        }
    }
}

fn skip_js_value(chars: &[char], mut i: usize) -> usize {
    let mut brace: i32 = 0;
    let mut paren: i32 = 0;
    let mut bracket: i32 = 0;
    let mut in_string: Option<char> = None;
    while i < chars.len() {
        let ch = chars[i];
        if let Some(quote) = in_string {
            if ch == '\\' {
                i = (i + 2).min(chars.len());
                continue;
            }
            if ch == quote {
                in_string = None;
            }
            i += 1;
            continue;
        }
        match ch {
            '"' | '\'' | '`' => in_string = Some(ch),
            '{' => brace += 1,
            '}' => {
                if brace == 0 && paren == 0 && bracket == 0 {
                    return i;
                }
                brace -= 1;
            }
            '(' => paren += 1,
            ')' => paren = paren.saturating_sub(1),
            '[' => bracket += 1,
            ']' => bracket = bracket.saturating_sub(1),
            ',' if brace == 0 && paren == 0 && bracket == 0 => return i,
            _ => {}
        }
        i += 1;
    }
    chars.len()
}

fn preceded_by_function_keyword(source: &str, ident_start: usize) -> bool {
    let before = source[..ident_start].trim_end();
    before.ends_with("function")
}

fn parse_frontend_invokes(ts: &str) -> BTreeMap<String, BTreeSet<String>> {
    let chars: Vec<char> = ts.chars().collect();
    let mut commands: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    let mut i = 0;
    while i < chars.len() {
        let at_invoke_safe = starts_with_at(&chars, i, "invokeSafe")
            && chars
                .get(i + "invokeSafe".len())
                .is_none_or(|ch| !is_ident_char(*ch))
            && (i == 0 || !is_ident_char(chars[i - 1]));
        let at_invoke = !at_invoke_safe
            && starts_with_at(&chars, i, "invoke")
            && chars
                .get(i + "invoke".len())
                .is_none_or(|ch| !is_ident_char(*ch))
            && (i == 0 || !is_ident_char(chars[i - 1]));
        if !at_invoke && !at_invoke_safe {
            i += 1;
            continue;
        }
        let ident_len = if at_invoke_safe {
            "invokeSafe".len()
        } else {
            "invoke".len()
        };
        if at_invoke_safe && preceded_by_function_keyword(ts, byte_index_for_char(&chars, i)) {
            i += ident_len;
            continue;
        }
        let mut cursor = skip_js_generic(&chars, i + ident_len);
        cursor = skip_ws(&chars, cursor);
        if chars.get(cursor) != Some(&'(') {
            i += ident_len;
            continue;
        }
        cursor = skip_ws(&chars, cursor + 1);
        let Some((command, next)) = parse_js_string(&chars, cursor) else {
            i += ident_len;
            continue;
        };
        cursor = skip_ws(&chars, next);
        let mut keys = BTreeSet::new();
        if chars.get(cursor) == Some(&',') {
            cursor = skip_ws(&chars, cursor + 1);
            if starts_with_at(&chars, cursor, "undefined")
                && chars
                    .get(cursor + "undefined".len())
                    .is_none_or(|ch| !is_ident_char(*ch))
            {
                // invokeSafe(cmd, undefined, fallback)
            } else if chars.get(cursor) == Some(&'{') {
                let (parsed, _) = parse_js_object_keys(&chars, cursor);
                keys = parsed;
            } else if chars.get(cursor) != Some(&')') {
                panic!("unexpected second argument for invoke {command}");
            }
        }
        if let Some(existing) = commands.get(&command) {
            assert_eq!(
                existing, &keys,
                "frontend invoked {command} with inconsistent wire keys"
            );
        } else {
            commands.insert(command, keys);
        }
        i += ident_len;
    }
    commands
}

fn byte_index_for_char(chars: &[char], char_index: usize) -> usize {
    chars[..char_index].iter().map(|ch| ch.len_utf8()).sum()
}

fn sorted_diff(left: &BTreeSet<String>, right: &BTreeSet<String>) -> (Vec<String>, Vec<String>) {
    (
        left.difference(right).cloned().collect(),
        right.difference(left).cloned().collect(),
    )
}

fn extract_backticked_tokens(section: &str) -> Vec<String> {
    let mut tokens = Vec::new();
    let chars: Vec<char> = section.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        if chars[i] == '`' {
            i += 1;
            let start = i;
            while i < chars.len() && chars[i] != '`' {
                i += 1;
            }
            if i < chars.len() {
                tokens.push(chars[start..i].iter().collect());
                i += 1;
                continue;
            }
        }
        i += 1;
    }
    tokens
}

fn looks_like_repo_path(token: &str) -> bool {
    token.starts_with("src-tauri/")
        || token.starts_with("src/")
        || token.starts_with("docs/")
        || token.starts_with("scripts/")
        || token.starts_with("bucket/")
        || token.starts_with(".github/")
        || token.starts_with("skills/")
        || matches!(
            token,
            "package.json" | ".gitignore" | "AGENTS.md" | "README.md" | "README_zh-CN.md"
        )
}

fn contains_word_ignore_ascii_case(haystack: &str, word: &str) -> bool {
    let lower = haystack.to_ascii_lowercase();
    let word = word.to_ascii_lowercase();
    let bytes = lower.as_bytes();
    let needle = word.as_bytes();
    let mut start = 0;
    while let Some(rel) = lower[start..].find(&word) {
        let idx = start + rel;
        let before_ok = idx == 0 || !is_word_byte(bytes[idx - 1]);
        let after = idx + needle.len();
        let after_ok = after == bytes.len() || !is_word_byte(bytes[after]);
        if before_ok && after_ok {
            return true;
        }
        start = idx + 1;
    }
    false
}

fn is_word_byte(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || byte == b'_'
}

fn is_rust_test_attr(line: &str) -> bool {
    let trimmed = line.trim();
    trimmed == "#[test]"
        || trimmed == "#[tokio::test]"
        || (trimmed.starts_with("#[tokio::test(") && trimmed.ends_with(")]"))
}

fn is_other_rust_attr(line: &str) -> bool {
    let trimmed = line.trim();
    trimmed.starts_with("#[") && !is_rust_test_attr(trimmed)
}

fn is_fn_qualifier_prefix(prefix: &str) -> bool {
    let mut rest = prefix.trim();
    if rest.is_empty() {
        return true;
    }
    loop {
        rest = rest.trim();
        if rest.is_empty() {
            return true;
        }
        if let Some(after_pub) = rest.strip_prefix("pub") {
            rest = after_pub.trim();
            if let Some(after_paren) = rest.strip_prefix('(') {
                let Some(end) = after_paren.find(')') else {
                    return false;
                };
                rest = after_paren[end + 1..].trim();
            }
            continue;
        }
        if let Some(after) = rest.strip_prefix("async") {
            if after.chars().next().is_none_or(|ch| !is_ident_char(ch)) {
                rest = after;
                continue;
            }
        }
        if let Some(after) = rest.strip_prefix("const") {
            if after.chars().next().is_none_or(|ch| !is_ident_char(ch)) {
                rest = after;
                continue;
            }
        }
        if let Some(after) = rest.strip_prefix("unsafe") {
            if after.chars().next().is_none_or(|ch| !is_ident_char(ch)) {
                rest = after;
                continue;
            }
        }
        if let Some(after) = rest.strip_prefix("default") {
            if after.chars().next().is_none_or(|ch| !is_ident_char(ch)) {
                rest = after;
                continue;
            }
        }
        return false;
    }
}

fn is_attr_continuation_line(line: &str) -> bool {
    let trimmed = line.trim();
    trimmed == "]" || trimmed == ")]" || trimmed == ")" || trimmed.ends_with(")]")
}

fn same_line_has_test_attr_prefix(same_line_prefix: &str) -> bool {
    let rest = same_line_prefix.trim();
    if let Some(after) = rest
        .strip_prefix("#[test]")
        .or_else(|| rest.strip_prefix("#[tokio::test]"))
    {
        return is_fn_qualifier_prefix(after.trim());
    }
    if let Some(after) = rest.strip_prefix("#[tokio::test(") {
        let Some(end) = after.find(")]") else {
            return false;
        };
        return is_fn_qualifier_prefix(after[end + 2..].trim());
    }
    false
}

fn fn_is_preceded_by_test_attr(stripped: &str, fn_char_index: usize) -> bool {
    let prefix: String = stripped.chars().take(fn_char_index).collect();
    let fn_line = prefix.chars().filter(|ch| *ch == '\n').count();
    let lines: Vec<&str> = stripped.lines().collect();
    if fn_line >= lines.len() {
        return false;
    }

    let fn_col = prefix
        .rsplit_once('\n')
        .map(|(_, tail)| tail.len())
        .unwrap_or(prefix.len());
    let same_line_prefix = lines[fn_line].get(..fn_col).unwrap_or("");
    if same_line_has_test_attr_prefix(same_line_prefix) {
        return true;
    }
    if !is_fn_qualifier_prefix(same_line_prefix) {
        return false;
    }

    let mut idx = fn_line;
    while idx > 0 {
        idx -= 1;
        let trimmed = lines[idx].trim();
        if trimmed.is_empty() {
            continue;
        }
        if is_rust_test_attr(trimmed) {
            return true;
        }
        if is_other_rust_attr(trimmed)
            || is_fn_qualifier_prefix(trimmed)
            || (!trimmed.starts_with("#[") && is_attr_continuation_line(trimmed))
        {
            continue;
        }
        return false;
    }

    false
}

fn file_contains_test_fn(source: &str, fn_name: &str) -> bool {
    let stripped = strip_rust_comments(source);
    let chars: Vec<char> = stripped.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        if starts_with_at(&chars, i, "fn")
            && (i == 0 || !is_ident_char(chars[i - 1]))
            && chars
                .get(i + 2)
                .is_none_or(|ch| !is_ident_char(*ch))
        {
            let mut cursor = skip_ws(&chars, i + 2);
            if let Some((name, next)) = parse_ident(&chars, cursor) {
                cursor = skip_ws(&chars, next);
                if name == fn_name
                    && chars.get(cursor) == Some(&'(')
                    && fn_is_preceded_by_test_attr(&stripped, i)
                {
                    return true;
                }
            }
        }
        i += 1;
    }
    false
}

fn parse_rule_id(row: &str) -> Option<String> {
    let start = row.find("**R")?;
    let rest = &row[start + 2..];
    let mut chars = rest.chars();
    if chars.next() != Some('R') {
        return None;
    }
    let mut id = String::from("R");
    let mut saw_digit = false;
    for ch in chars {
        if ch.is_ascii_digit() {
            id.push(ch);
            saw_digit = true;
        } else {
            break;
        }
    }
    saw_digit.then_some(id)
}

fn split_markdown_table_columns(row: &str) -> Vec<String> {
    row.split('|').map(|col| col.trim().to_string()).collect()
}

fn token_is_valid_enforcer(root: &Path, token: &str) -> bool {
    if token.contains("::") {
        let Some((file_path, test_fn)) = token.split_once("::") else {
            return false;
        };
        let path = root.join(file_path);
        if !path.is_file() {
            return false;
        }
        let source = read_to_string(&path);
        file_contains_test_fn(&source, test_fn)
    } else if looks_like_repo_path(token) {
        root.join(token).exists()
    } else {
        false
    }
}

fn direct_rs_files(dir: &Path) -> Vec<PathBuf> {
    let mut files = Vec::new();
    let entries = fs::read_dir(dir).unwrap_or_else(|err| {
        panic!("failed to read {}: {err}", dir.display());
    });
    for entry in entries {
        let entry = entry.unwrap_or_else(|err| {
            panic!("failed to read entry in {}: {err}", dir.display());
        });
        let path = entry.path();
        if path.is_file() && path.extension().and_then(|ext| ext.to_str()) == Some("rs") {
            files.push(path);
        }
    }
    files.sort();
    files
}

fn extract_markdown_links(source: &str) -> Vec<String> {
    let chars: Vec<char> = source.chars().collect();
    let mut links = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        if chars[i] == '[' {
            let mut j = i + 1;
            while j < chars.len() && chars[j] != ']' && chars[j] != '\n' {
                j += 1;
            }
            if j < chars.len() && chars[j] == ']' && chars.get(j + 1) == Some(&'(') {
                let mut k = j + 2;
                let start = k;
                while k < chars.len() && chars[k] != ')' && chars[k] != '\n' {
                    k += 1;
                }
                if k < chars.len() && chars[k] == ')' {
                    links.push(chars[start..k].iter().collect::<String>().trim().to_string());
                    i = k + 1;
                    continue;
                }
            }
        }
        i += 1;
    }
    links
}

fn gitignore_has_entry(gitignore: &str, entry: &str) -> bool {
    gitignore.lines().any(|line| line.trim() == entry)
}

#[test]
fn tauri_commands_match_frontend_api_1_to_1() {
    let root = repo_root();
    let lib_rs = strip_rust_comments(&read_to_string(&root.join("src-tauri/src/lib.rs")));
    let tauri_ts = strip_ts_comments(&read_to_string(&root.join("src/api/tauri.ts")));

    let handler_names = parse_generate_handler(&lib_rs);
    let handler_set: BTreeSet<String> = handler_names.iter().cloned().collect();
    assert_eq!(
        handler_names.len(),
        handler_set.len(),
        "generate_handler![] contains duplicate command names: {handler_names:?}"
    );

    let rust_commands = parse_rust_commands(&lib_rs);
    let rust_defined: BTreeSet<String> = rust_commands.keys().cloned().collect();
    let (handler_only, defined_only) = sorted_diff(&handler_set, &rust_defined);
    assert!(
        handler_only.is_empty() && defined_only.is_empty(),
        "generate_handler vs #[tauri::command] mismatch: only in handler={handler_only:?}; only defined={defined_only:?}"
    );

    let frontend = parse_frontend_invokes(&tauri_ts);
    let frontend_names: BTreeSet<String> = frontend.keys().cloned().collect();
    let (rust_only, frontend_only) = sorted_diff(&handler_set, &frontend_names);
    assert!(
        rust_only.is_empty() && frontend_only.is_empty(),
        "Tauri command name mismatch: only in Rust={rust_only:?}; only in src/api/tauri.ts={frontend_only:?}"
    );

    let mut key_mismatches = Vec::new();
    for name in &handler_names {
        let rust_keys = &rust_commands[name].wire_keys;
        let js_keys = &frontend[name];
        if rust_keys != js_keys {
            let (rust_extra, js_extra) = sorted_diff(rust_keys, js_keys);
            key_mismatches.push(format!(
                "{name}: rust={rust_keys:?} js={js_keys:?} rust_only={rust_extra:?} js_only={js_extra:?}"
            ));
        }
    }
    assert!(
        key_mismatches.is_empty(),
        "Tauri command wire-key mismatch:\n{}",
        key_mismatches.join("\n")
    );
}

#[test]
fn rules_matrix_references_existing_paths_and_tests() {
    let root = repo_root();
    let rules = read_to_string(&root.join("docs/rules.md"));
    let start = rules
        .find("## 1. Automated Hard Gates Matrix")
        .expect("docs/rules.md missing '## 1. Automated Hard Gates Matrix'");
    let rest = &rules[start..];
    let end = rest
        .find("## 2.")
        .expect("docs/rules.md missing '## 2.' after the enforcement matrix");
    let section1 = &rest[..end];
    assert!(
        !section1.trim().is_empty(),
        "docs/rules.md Section 1 must be non-empty"
    );
    assert!(
        !contains_word_ignore_ascii_case(section1, "TBD")
            && !contains_word_ignore_ascii_case(section1, "TODO"),
        "docs/rules.md Section 1 must not contain TBD/TODO placeholders"
    );

    let mut rule_ids = Vec::new();
    let mut seen_rule_ids = BTreeSet::new();
    for line in section1.lines() {
        let trimmed = line.trim();
        if !trimmed.starts_with("| **R") {
            continue;
        }
        let rule_id = parse_rule_id(trimmed)
            .unwrap_or_else(|| panic!("failed to parse rule ID from matrix row: {trimmed}"));
        assert!(
            seen_rule_ids.insert(rule_id.clone()),
            "docs/rules.md Section 1 contains duplicate rule ID {rule_id}"
        );
        rule_ids.push(rule_id.clone());

        let columns = split_markdown_table_columns(trimmed);
        assert!(
            columns.len() >= 5,
            "matrix row {rule_id} must have Rule, Guardrail, Automated Enforcer, and Gate columns"
        );
        let enforcer = &columns[3];
        let has_valid_enforcer = extract_backticked_tokens(enforcer)
            .iter()
            .any(|token| token_is_valid_enforcer(&root, token));
        assert!(
            has_valid_enforcer,
            "matrix row {rule_id} Automated Enforcer column must contain at least one backticked valid repo path or path::test_fn token"
        );
    }

    let expected_rule_ids: BTreeSet<String> = (1..=14).map(|n| format!("R{n}")).collect();
    assert_eq!(
        seen_rule_ids, expected_rule_ids,
        "docs/rules.md Section 1 must list exactly R1..=R14 with no missing rows; found {rule_ids:?}"
    );

    let mut validated = BTreeSet::new();
    for token in extract_backticked_tokens(section1) {
        if token.contains("::") {
            let (file_path, test_fn) = token
                .split_once("::")
                .unwrap_or_else(|| panic!("invalid path::fn token {token}"));
            let path = root.join(file_path);
            assert!(
                path.is_file(),
                "rules matrix references missing file {file_path} from token {token}"
            );
            let source = read_to_string(&path);
            assert!(
                file_contains_test_fn(&source, test_fn),
                "rules matrix references missing #[test]/#[tokio::test] fn {test_fn} in {file_path}"
            );
            validated.insert(token);
        } else if looks_like_repo_path(&token) {
            let path = root.join(&token);
            assert!(
                path.exists(),
                "rules matrix references missing path {token}"
            );
            validated.insert(token);
        }
    }
    assert!(
        validated.len() >= 15,
        "expected at least 15 distinct path/test references in Section 1, found {}",
        validated.len()
    );
}

#[test]
fn repo_docs_links_resolve_locally() {
    let root = repo_root();
    for relative in ["docs/rules.md", "AGENTS.md"] {
        let doc_path = root.join(relative);
        let source = read_to_string(&doc_path);
        let parent = doc_path
            .parent()
            .unwrap_or_else(|| panic!("{relative} has no parent directory"));
        for target in extract_markdown_links(&source) {
            if target.starts_with("http://")
                || target.starts_with("https://")
                || target.starts_with("mailto:")
                || target.starts_with('#')
            {
                continue;
            }
            let without_fragment = target.split('#').next().unwrap_or(&target);
            if without_fragment.is_empty() {
                continue;
            }
            let resolved = parent.join(without_fragment);
            assert!(
                resolved.exists(),
                "{relative} link target {target} does not exist at {}",
                resolved.display()
            );
        }
    }
}

#[test]
fn safety_and_hygiene_invariants() {
    let root = repo_root();
    let tests_dir = root.join("src-tauri/tests");
    let test_files = direct_rs_files(&tests_dir);
    assert!(
        test_files.len() >= 4,
        "src-tauri/tests must contain at least 4 .rs files so the forbid(unsafe_code) check cannot pass vacuously, found {}",
        test_files.len()
    );

    let mut forbid_targets = test_files;
    forbid_targets.push(root.join("src-tauri/src/lib.rs"));
    forbid_targets.push(root.join("src-tauri/src/bin/whisper-flow-doctor.rs"));
    for path in &forbid_targets {
        let source = strip_rust_comments(&read_to_string(path));
        assert!(
            source
                .lines()
                .any(|line| line.trim() == "#![forbid(unsafe_code)]"),
            "{} must declare #![forbid(unsafe_code)] as a standalone crate attribute",
            path.display()
        );
    }

    let engine = strip_rust_comments(&read_to_string(&root.join("src-tauri/src/engine.rs")));
    for needle in [".no_proxy()", "PROXY_ENV_KEYS", "CREATE_NO_WINDOW"] {
        assert!(
            engine.contains(needle),
            "src-tauri/src/engine.rs must contain {needle}"
        );
    }

    let models = strip_rust_comments(&read_to_string(&root.join("src-tauri/src/models.rs")));
    assert!(
        models.contains("CREATE_NO_WINDOW"),
        "src-tauri/src/models.rs must contain CREATE_NO_WINDOW"
    );

    let gitignore = read_to_string(&root.join(".gitignore"));
    for entry in [
        "target/",
        "dist/",
        "node_modules/",
        "release-artifacts/",
        "_cursor_*.md",
        ".playwright-mcp/",
    ] {
        assert!(
            gitignore_has_entry(&gitignore, entry),
            ".gitignore must contain a line for {entry}"
        );
    }

    if let Ok(output) = std::process::Command::new("git")
        .args([
            "ls-files",
            "--",
            "target",
            "dist",
            "node_modules",
            "release-artifacts",
            ".playwright-mcp",
            ".env",
            "_cursor_*",
        ])
        .current_dir(&root)
        .output()
    {
        if output.status.success() {
            let stdout = String::from_utf8_lossy(&output.stdout);
            assert!(
                stdout.trim().is_empty(),
                "ignored runtime-bloat paths must stay untracked, but git ls-files reported:\n{stdout}"
            );
        }
    }
}

#[test]
fn test_attr_matcher_rejects_adjacent_helpers_and_accepts_real_tests() {
    let sample = r##"
#[test]
fn real_test() {}

fn adjacent_helper() {}

#[tokio::test(flavor = "multi_thread")]
async fn param_tokio_test() {}

fn spoof_after_string() {
    let _s = "#[test]";
}
fn not_a_test() {}
"##;
    assert!(file_contains_test_fn(sample, "real_test"));
    assert!(file_contains_test_fn(sample, "param_tokio_test"));
    assert!(!file_contains_test_fn(sample, "adjacent_helper"));
    assert!(!file_contains_test_fn(sample, "spoof_after_string"));
    assert!(!file_contains_test_fn(sample, "not_a_test"));
}
