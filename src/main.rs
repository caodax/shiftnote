//! shiftnote: deterministic validation of session handoff cards.
//!
//! The CLI reads text only. It never calls a model, never uses the network,
//! never executes inspected code, and never modifies a user file.

use std::fmt::Write as FmtWrite;
use std::fs;
use std::io::Write as IoWrite;
use std::path::{Path, PathBuf};

const REQUIRED_SECTIONS: [&str; 5] = [
    "## Verified",
    "## Assumptions",
    "## Hard constraints (verbatim)",
    "## Next step",
    "## Do not touch",
];

const SKIP_DIRS: [&str; 6] = [".git", "node_modules", "dist", "build", "target", ".undostack"];

const COMPLETION_WORDS: [&str; 5] = ["done", "verified", "passed", "confirmed", "fixed"];

const SOURCE_EXTS: [&str; 20] = [
    "rs", "py", "js", "ts", "tsx", "jsx", "go", "c", "h", "cpp", "hpp", "java",
    "kt", "sh", "rb", "cs", "php", "swift", "scala", "sql",
];

const HASH_COMMENT_EXTS: [&str; 6] = ["py", "sh", "rb", "yaml", "yml", "toml"];

const TEMPLATE: &str = "\
## Verified

- <verified fact with the command run and the observed result>

## Assumptions

- <assumption that is not yet proven>

## Hard constraints (verbatim)

<copy each line of constraints.md verbatim, one line per constraint>

## Next step

- <single concrete action for the next agent>

## Do not touch

- <file, path, or action that must remain untouched>
";

const USAGE: &str = "\
Usage: shiftnote [OPTIONS] <PATH>

Validate handoff cards and the English facade with deterministic text rules.

Options:
  --json                   Print findings as a JSON array
  --fix-hint               Append one actionable English fix instruction per finding
  --template               Print the blank five-section template and exit 0
  --constraints <PATH>     Use this constraints file instead of constraints.md
  --                       Treat remaining arguments as paths
  -h, --help               Print this usage text and exit 0

Exit codes:
  0  No errors (clean, or warnings only)
  1  At least one error
  2  Invalid arguments
";

#[derive(Clone, Debug, PartialEq, Eq)]
struct Finding {
    file: String,
    line: usize,
    rule: &'static str,
    snippet: String,
    severity: &'static str,
    hint: String,
    fix_hint: String,
}

#[derive(Clone, Debug)]
struct Section {
    title: String,
    line_no: usize,
    body_start: usize,
    body_end: usize,
}

fn finding(
    file: &str,
    line: usize,
    rule: &'static str,
    snippet: &str,
    severity: &'static str,
    hint: impl Into<String>,
    fix_hint: impl Into<String>,
) -> Finding {
    Finding {
        file: file.to_string(),
        line,
        rule,
        snippet: snippet.to_string(),
        severity,
        hint: hint.into(),
        fix_hint: fix_hint.into(),
    }
}

fn is_chinese_char(c: char) -> bool {
    matches!(
        c as u32,
        0x3400..=0x4DBF
            | 0x4E00..=0x9FFF
            | 0xF900..=0xFAFF
            | 0x3000..=0x303F
            | 0xFF00..=0xFFEF
            | 0x20000..=0x2FA1F
    )
}

fn has_chinese(text: &str) -> bool {
    text.chars().any(is_chinese_char)
}

fn escape_non_ascii(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut units = [0u16; 2];
    for c in text.chars() {
        if c.is_ascii() {
            out.push(c);
        } else {
            for unit in c.encode_utf16(&mut units) {
                let _ = write!(&mut out, "\\u{:04X}", unit);
            }
        }
    }
    out
}

fn json_escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut units = [0u16; 2];
    for c in text.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => {
                let _ = write!(&mut out, "\\u{:04X}", c as u32);
            }
            c if c.is_ascii() => out.push(c),
            c => {
                for unit in c.encode_utf16(&mut units) {
                    let _ = write!(&mut out, "\\u{:04X}", unit);
                }
            }
        }
    }
    out
}

fn starts_with_ignore_ascii_case(text: &str, prefix: &str) -> bool {
    text.len() >= prefix.len()
        && text.as_bytes()[..prefix.len()].eq_ignore_ascii_case(prefix.as_bytes())
}

fn is_metadata_line(line: &str) -> bool {
    let trimmed = line.trim_start();
    starts_with_ignore_ascii_case(trimmed, "Description:")
        || starts_with_ignore_ascii_case(trimmed, "Topics:")
}

fn is_skipped_dir(name: &str) -> bool {
    SKIP_DIRS.contains(&name)
}

fn normalize_display(path: &str) -> String {
    let trimmed = path.trim_end_matches(['/', '\\']);
    trimmed.replace('\\', "/")
}

fn parse_sections(lines: &[&str]) -> Vec<Section> {
    let mut headings: Vec<(usize, String)> = Vec::new();
    let mut in_fence = false;
    for (idx, raw) in lines.iter().enumerate() {
        let trimmed = raw.trim();
        if trimmed.starts_with("```") {
            in_fence = !in_fence;
            continue;
        }
        if in_fence {
            continue;
        }
        if trimmed.starts_with("## ") && !trimmed.starts_with("### ") {
            headings.push((idx, trimmed.to_string()));
        }
    }
    let mut sections = Vec::with_capacity(headings.len());
    for (i, (start, title)) in headings.iter().enumerate() {
        let body_end = if i + 1 < headings.len() {
            headings[i + 1].0
        } else {
            lines.len()
        };
        sections.push(Section {
            title: title.clone(),
            line_no: start + 1,
            body_start: start + 1,
            body_end,
        });
    }
    sections
}

fn is_template(file_name: &str, content: &str) -> bool {
    file_name.to_ascii_lowercase().contains("template")
        || content.contains("<copy each line of constraints.md")
}

fn is_card_candidate(file_name: &str, sections: &[Section]) -> bool {
    let lower = file_name.to_ascii_lowercase();
    if !lower.ends_with(".md") {
        return false;
    }
    if lower.ends_with(".handoff.md") || has_chinese(file_name) {
        return true;
    }
    sections
        .iter()
        .any(|sec| REQUIRED_SECTIONS.contains(&sec.title.as_str()))
}

fn find_completion_word(line: &str) -> Option<&'static str> {
    let bytes = line.as_bytes();
    let mut start: Option<usize> = None;
    let mut end = 0usize;
    for i in 0..=bytes.len() {
        if i < bytes.len() && bytes[i].is_ascii_alphabetic() {
            if start.is_none() {
                start = Some(i);
            }
            end = i + 1;
        } else if let Some(begin) = start.take() {
            let word = &line[begin..end];
            for candidate in COMPLETION_WORDS {
                if word.eq_ignore_ascii_case(candidate) {
                    return Some(candidate);
                }
            }
        }
    }
    None
}

fn has_chinese_in_comment(line: &str, hash_comment: bool) -> bool {
    let Some(pos) = line.find(is_chinese_char) else {
        return false;
    };
    let prefix = &line[..pos];
    let mut in_string = false;
    let mut escaped = false;
    for byte in prefix.bytes() {
        if escaped {
            escaped = false;
        } else if byte == b'\\' {
            escaped = true;
        } else if byte == b'"' {
            in_string = !in_string;
        }
    }
    if in_string {
        return false;
    }
    prefix.contains("//")
        || prefix.contains("/*")
        || prefix.trim_start().starts_with('*')
        || (hash_comment && prefix.contains('#'))
}

fn validate_facade(file: &str, file_name: &str, lines: &[&str], findings: &mut Vec<Finding>) {
    if has_chinese(file_name) {
        findings.push(finding(
            file,
            1,
            "english-facade",
            file_name,
            "error",
            "File name contains Chinese characters.",
            "Rename the file to an ASCII-only English name.",
        ));
    }

    if file_name.eq_ignore_ascii_case("readme.md") {
        if let Some((idx, line)) = lines
            .iter()
            .enumerate()
            .find(|(_, l)| l.trim_start().starts_with("# "))
        {
            if has_chinese(line) {
                findings.push(finding(
                    file,
                    idx + 1,
                    "english-facade",
                    line,
                    "error",
                    "README main title contains Chinese characters.",
                    "Use an English ASCII main title in README.md.",
                ));
            }
        }
    }

    let ext = file_name
        .rsplit_once('.')
        .map(|(_, ext)| ext.to_ascii_lowercase())
        .unwrap_or_default();
    let is_source = SOURCE_EXTS.contains(&ext.as_str());
    let hash_comment = HASH_COMMENT_EXTS.contains(&ext.as_str());

    for (idx, line) in lines.iter().enumerate() {
        if is_metadata_line(line) && has_chinese(line) {
            findings.push(finding(
                file,
                idx + 1,
                "english-facade",
                line,
                "error",
                "Description or Topics line contains Chinese characters.",
                "Rewrite the Description or Topics line in English ASCII.",
            ));
        }
        if is_source && has_chinese_in_comment(line, hash_comment) {
            findings.push(finding(
                file,
                idx + 1,
                "english-facade",
                line,
                "error",
                "Source code comment contains Chinese characters.",
                "Rewrite the source code comment in English ASCII.",
            ));
        }
    }
}

fn validate_sections(file: &str, sections: &[Section], findings: &mut Vec<Finding>) {
    let mut found: Vec<(usize, usize)> = Vec::new();
    for (sec_idx, sec) in sections.iter().enumerate() {
        if let Some(req_idx) = REQUIRED_SECTIONS.iter().position(|h| *h == sec.title) {
            found.push((req_idx, sec_idx));
        } else {
            findings.push(finding(
                file,
                sec.line_no,
                "sections",
                &sec.title,
                "error",
                format!("Unexpected level-2 heading `{}` in a five-section card.", sec.title),
                "Remove or demote the unexpected level-2 heading so only the five required sections remain.",
            ));
        }
    }

    for (req_idx, required) in REQUIRED_SECTIONS.iter().enumerate() {
        if !found.iter().any(|(ri, _)| *ri == req_idx) {
            findings.push(finding(
                file,
                1,
                "sections",
                "",
                "error",
                format!("Missing required section `{}`.", required),
                format!("Insert the `{}` heading in the fixed five-section order.", required),
            ));
        }
    }

    for pair in found.windows(2) {
        if pair[0].0 >= pair[1].0 {
            let sec = &sections[pair[1].1];
            findings.push(finding(
                file,
                sec.line_no,
                "sections",
                &sec.title,
                "error",
                format!("Section `{}` is out of the required order.", sec.title),
                "Reorder the five headings to: Verified, Assumptions, Hard constraints (verbatim), Next step, Do not touch.",
            ));
        }
    }
}

fn validate_constraints_lines(
    file: &str,
    constraints_text: &str,
    card_lines: &[&str],
    sections: &[Section],
    constraints_display: &str,
    findings: &mut Vec<Finding>,
) {
    let body: Vec<&str> = match sections.iter().find(|s| s.title == REQUIRED_SECTIONS[2]) {
        Some(sec) => card_lines[sec.body_start..sec.body_end].to_vec(),
        None => Vec::new(),
    };
    for (idx, raw) in constraints_text.lines().enumerate() {
        if raw.trim().is_empty() {
            continue;
        }
        let line_no = idx + 1;
        if !body.iter().any(|line| *line == raw) {
            findings.push(finding(
                file,
                line_no,
                "constraints-verbatim",
                raw,
                "error",
                format!("Missing verbatim constraint from {} line {}.", constraints_display, line_no),
                format!(
                    "Copy {} line {} verbatim as its own line under `## Hard constraints (verbatim)`.",
                    constraints_display, line_no
                ),
            ));
        }
    }
}

fn validate_assumptions(file: &str, lines: &[&str], sections: &[Section], findings: &mut Vec<Finding>) {
    if let Some(sec) = sections.iter().find(|s| s.title == REQUIRED_SECTIONS[1]) {
        for idx in sec.body_start..sec.body_end {
            let line = lines[idx];
            if line.trim().is_empty() {
                continue;
            }
            if let Some(word) = find_completion_word(line) {
                findings.push(finding(
                    file,
                    idx + 1,
                    "assumptions-no-completion",
                    line,
                    "warning",
                    format!("Assumption contains completion word `{}`.", word),
                    "Move this item to `## Verified` with evidence or rephrase it as an unverified assumption.",
                ));
            }
        }
    }
}

fn validate_nonempty(file: &str, lines: &[&str], sections: &[Section], findings: &mut Vec<Finding>) {
    let next_step = sections.iter().find(|s| s.title == REQUIRED_SECTIONS[3]);
    let next_ok = next_step.map_or(false, |sec| {
        lines[sec.body_start..sec.body_end].iter().any(|line| {
            let trimmed = line.trim();
            !trimmed.is_empty() && !matches!(trimmed, "-" | "*" | "+")
        })
    });
    if !next_ok {
        let (line_no, snippet) = next_step.map_or((1, ""), |sec| (sec.line_no, sec.title.as_str()));
        findings.push(finding(
            file,
            line_no,
            "nonempty-sections",
            snippet,
            "error",
            "Next step section is empty or missing.",
            "Add at least one concrete action under `## Next step`.",
        ));
    }

    let do_not_touch = sections.iter().find(|s| s.title == REQUIRED_SECTIONS[4]);
    let touch_ok = do_not_touch.map_or(false, |sec| {
        lines[sec.body_start..sec.body_end].iter().any(|line| {
            let trimmed = line.trim();
            !trimmed.is_empty() && !matches!(trimmed, "-" | "*" | "+")
        })
    });
    if !touch_ok {
        let (line_no, snippet) = do_not_touch.map_or((1, ""), |sec| (sec.line_no, sec.title.as_str()));
        findings.push(finding(
            file,
            line_no,
            "nonempty-sections",
            snippet,
            "error",
            "Do not touch section is empty or missing.",
            "Add at least one bullet item under `## Do not touch`.",
        ));
    }
}

fn validate_card_rules(
    file: &str,
    content: &str,
    constraints_text: Option<&str>,
    constraints_display: &str,
    findings: &mut Vec<Finding>,
) {
    let lines: Vec<&str> = content.lines().collect();
    let sections = parse_sections(&lines);
    validate_sections(file, &sections, findings);
    match constraints_text {
        Some(text) => validate_constraints_lines(
            file,
            text,
            &lines,
            &sections,
            constraints_display,
            findings,
        ),
        None => findings.push(finding(
            file,
            1,
            "constraints-verbatim",
            "",
            "error",
            format!("Constraints file not found: {}; provide --constraints <PATH> or place constraints.md beside the card.", constraints_display),
            "Create constraints.md beside the handoff card or pass --constraints <PATH>.",
        )),
    }
    validate_assumptions(file, &lines, &sections, findings);
    validate_nonempty(file, &lines, &sections, findings);
}

fn walk(dir: &Path, display: &str, out: &mut Vec<(String, PathBuf)>) {
    let mut entries: Vec<_> = match fs::read_dir(dir) {
        Ok(iter) => iter.filter_map(|entry| entry.ok()).collect(),
        Err(_) => return,
    };
    entries.sort_by_key(|entry| entry.file_name());
    for entry in entries {
        let name = entry.file_name().to_string_lossy().into_owned();
        let file_type = match entry.file_type() {
            Ok(ft) => ft,
            Err(_) => continue,
        };
        let child_display = format!("{}/{}", display, name);
        if file_type.is_dir() {
            if !is_skipped_dir(&name) {
                walk(&entry.path(), &child_display, out);
            }
        } else if file_type.is_file() {
            out.push((child_display, entry.path()));
        }
    }
}

fn format_human(f: &Finding, fix_hint: bool) -> String {
    let hint = if fix_hint {
        format!("{} Fix: {}", f.hint, f.fix_hint)
    } else {
        f.hint.clone()
    };
    format!(
        "file: {} | line: {} | rule: {} | severity: {} | hint: {}\n",
        escape_non_ascii(&f.file),
        f.line,
        f.rule,
        f.severity,
        escape_non_ascii(&hint)
    )
}

fn format_json(findings: &[Finding], fix_hint: bool) -> String {
    if findings.is_empty() {
        return "[]\n".to_string();
    }
    let mut out = String::from("[\n");
    for (idx, f) in findings.iter().enumerate() {
        let hint = if fix_hint {
            format!("{} Fix: {}", f.hint, f.fix_hint)
        } else {
            f.hint.clone()
        };
        let comma = if idx + 1 == findings.len() { "" } else { "," };
        let _ = writeln!(
            out,
            "  {{\"file\":\"{}\",\"line\":{},\"rule\":\"{}\",\"snippet\":\"{}\",\"severity\":\"{}\",\"hint\":\"{}\"}}{}",
            json_escape(&f.file),
            f.line,
            json_escape(f.rule),
            json_escape(&f.snippet),
            json_escape(f.severity),
            json_escape(&hint),
            comma
        );
    }
    out.push_str("]\n");
    out
}

fn run<I, W1, W2>(args: I, out: &mut W1, err: &mut W2) -> i32
where
    I: IntoIterator<Item = String>,
    W1: IoWrite,
    W2: IoWrite,
{
    let mut json = false;
    let mut fix_hint = false;
    let mut template = false;
    let mut constraints_arg: Option<String> = None;
    let mut positional: Option<String> = None;
    let mut positional_only = false;
    let mut iter = args.into_iter().peekable();

    while let Some(arg) = iter.next() {
        if positional_only {
            if positional.is_some() {
                let _ = err.write_all(USAGE.as_bytes());
                return 2;
            }
            positional = Some(arg);
            continue;
        }
        match arg.as_str() {
            "--" => positional_only = true,
            "--json" => json = true,
            "--fix-hint" => fix_hint = true,
            "--template" => template = true,
            "-h" | "--help" => {
                let _ = out.write_all(USAGE.as_bytes());
                return 0;
            }
            "--constraints" => match iter.next() {
                Some(value) => constraints_arg = Some(value),
                None => {
                    let _ = err.write_all(USAGE.as_bytes());
                    return 2;
                }
            },
            _ if arg.starts_with('-') => {
                let _ = err.write_all(USAGE.as_bytes());
                return 2;
            }
            _ => {
                if positional.is_some() {
                    let _ = err.write_all(USAGE.as_bytes());
                    return 2;
                }
                positional = Some(arg);
            }
        }
    }

    if template {
        let _ = out.write_all(TEMPLATE.as_bytes());
        return 0;
    }

    let target_str = match positional {
        Some(value) => value,
        None => {
            let _ = err.write_all(USAGE.as_bytes());
            return 2;
        }
    };

    let explicit_constraints = match constraints_arg {
        Some(raw) => {
            let path = PathBuf::from(&raw);
            if !path.is_file() {
                let _ = err.write_all(USAGE.as_bytes());
                return 2;
            }
            Some(path)
        }
        None => None,
    };

    let target = PathBuf::from(&target_str);
    let display_root = normalize_display(&target_str);
    let mut files: Vec<(String, PathBuf)> = Vec::new();
    if target.is_file() {
        files.push((display_root, target));
    } else if target.is_dir() {
        walk(&target, &display_root, &mut files);
    } else {
        let _ = err.write_all(USAGE.as_bytes());
        return 2;
    }

    let mut findings: Vec<Finding> = Vec::new();
    for (display, path) in &files {
        let Ok(content) = fs::read_to_string(path) else {
            continue;
        };
        let lines: Vec<&str> = content.lines().collect();
        let file_name = path
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_else(|| display.clone());
        validate_facade(display, &file_name, &lines, &mut findings);
        let sections = parse_sections(&lines);
        if !is_template(&file_name, &content) && is_card_candidate(&file_name, &sections) {
            let constraints_path = match &explicit_constraints {
                Some(path) => path.clone(),
                None => match path.parent() {
                    Some(parent) => parent.join("constraints.md"),
                    None => PathBuf::from("constraints.md"),
                },
            };
            let constraints_text = fs::read_to_string(&constraints_path).ok();
            let constraints_display = normalize_display(&constraints_path.to_string_lossy());
            validate_card_rules(
                display,
                &content,
                constraints_text.as_deref(),
                &constraints_display,
                &mut findings,
            );
        }
    }

    findings.sort_by(|a, b| {
        a.file
            .cmp(&b.file)
            .then(a.line.cmp(&b.line))
            .then(a.rule.cmp(&b.rule))
    });

    let output = if json {
        format_json(&findings, fix_hint)
    } else if findings.is_empty() {
        "OK: no issues found\n".to_string()
    } else {
        findings
            .iter()
            .map(|f| format_human(f, fix_hint))
            .collect()
    };
    let _ = out.write_all(output.as_bytes());

    if findings.iter().any(|f| f.severity == "error") {
        1
    } else {
        0
    }
}

fn main() {
    let mut stdout = std::io::stdout().lock();
    let mut stderr = std::io::stderr().lock();
    let code = run(std::env::args().skip(1), &mut stdout, &mut stderr);
    std::process::exit(code);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture(relative: &str) -> String {
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join(relative)
            .to_string_lossy()
            .into_owned()
    }

    fn invoke(args: &[&str]) -> (i32, String, String) {
        let mut out = Vec::new();
        let mut err = Vec::new();
        let owned: Vec<String> = args.iter().map(|s| (*s).to_string()).collect();
        let code = run(owned, &mut out, &mut err);
        (
            code,
            String::from_utf8(out).expect("stdout is UTF-8"),
            String::from_utf8(err).expect("stderr is UTF-8"),
        )
    }

    fn clean_card() -> String {
        format!(
            "{}\n\n- observed fact\n\n{}\n\n- unverified belief\n\n{}\n\nNever touch the network.\n\n{}\n\n- do one thing\n\n{}\n\n- Do not publish.\n",
            REQUIRED_SECTIONS[0],
            REQUIRED_SECTIONS[1],
            REQUIRED_SECTIONS[2],
            REQUIRED_SECTIONS[3],
            REQUIRED_SECTIONS[4]
        )
    }

    fn rules_only(content: &str, constraints: &str) -> Vec<Finding> {
        let mut findings = Vec::new();
        validate_card_rules("CARD.md", content, Some(constraints), "constraints.md", &mut findings);
        findings
    }

    #[test]
    fn template_is_ascii_and_has_all_five_headings_in_order() {
        let (code, out, err) = invoke(&["--template"]);
        assert_eq!(code, 0);
        assert!(err.is_empty());
        assert!(out.is_ascii());
        let positions: Vec<usize> = REQUIRED_SECTIONS
            .iter()
            .map(|heading| out.find(heading).expect("heading present"))
            .collect();
        assert!(positions.windows(2).all(|w| w[0] < w[1]));
    }

    #[test]
    fn usage_errors_exit_two() {
        for args in [
            vec![],
            vec!["--unknown", "tests/clean"],
            vec!["--constraints"],
            vec!["tests/clean", "tests/dirty"],
            vec!["does/not/exist"],
            vec!["--constraints", "does/not/exist.md", "tests/clean"],
        ] {
            let (code, out, err) = invoke(&args);
            assert_eq!(code, 2, "args: {:?}", args);
            assert!(out.is_empty());
            assert!(err.starts_with("Usage: shiftnote"));
            assert!(err.is_ascii());
        }
    }

    #[test]
    fn clean_sample_passes_with_zero_findings() {
        let path = fixture("tests/clean");
        let (code, out, err) = invoke(&[&path]);
        assert_eq!(code, 0);
        assert!(err.is_empty());
        assert_eq!(out, "OK: no issues found\n");
        assert!(out.is_ascii());
    }

    #[test]
    fn dirty_sample_triggers_all_five_rules_ascii_only() {
        let path = fixture("tests/dirty");
        let (code, out, err) = invoke(&[&path]);
        assert_eq!(code, 1);
        assert!(err.is_empty());
        assert!(out.is_ascii());
        for rule in [
            "sections",
            "constraints-verbatim",
            "assumptions-no-completion",
            "nonempty-sections",
            "english-facade",
        ] {
            assert!(out.contains(rule), "missing rule {}", rule);
        }
        assert!(out.contains("line 2"));
        assert!(out.contains("line 3"));
        assert!(out.contains("\\u4EA4\\u63A5\\u5361"));
    }

    #[test]
    fn json_output_has_fixed_fields_and_escapes_chinese() {
        let path = fixture("tests/dirty");
        let (code, out, err) = invoke(&["--json", &path]);
        assert_eq!(code, 1);
        assert!(err.is_empty());
        assert!(out.is_ascii());
        assert!(out.starts_with("[\n"));
        assert!(out.ends_with("]\n"));
        for line in out.lines().skip(1).take(out.lines().count().saturating_sub(2)) {
            let trimmed = line.trim().trim_end_matches(',');
            assert!(trimmed.starts_with("{\"file\":\""));
            for key in [
                "\"file\":",
                "\"line\":",
                "\"rule\":",
                "\"snippet\":",
                "\"severity\":",
                "\"hint\":",
            ] {
                assert!(trimmed.contains(key), "missing {} in {}", key, trimmed);
            }
        }
        assert!(out.contains("\\u5DF2 verified \\u8BE5\\u5047\\u8BBE"));
    }

    #[test]
    fn fix_hint_appends_actionable_instruction() {
        let path = fixture("tests/dirty");
        let (code, out, _) = invoke(&["--fix-hint", &path]);
        assert_eq!(code, 1);
        let lines: Vec<&str> = out.lines().collect();
        assert!(!lines.is_empty());
        assert!(lines.iter().all(|line| line.contains("Fix: ")));
    }

    #[test]
    fn explicit_constraints_file_is_honored() {
        let card = fixture("tests/clean/HANDOFF.md");
        let constraints = fixture("tests/clean/constraints.md");
        let (code, out, err) = invoke(&["--constraints", &constraints, &card]);
        assert_eq!(code, 0);
        assert!(err.is_empty());
        assert_eq!(out, "OK: no issues found\n");
    }

    #[test]
    fn warning_only_returns_zero() {
        let content = clean_card().replace("- unverified belief", "- verified belief");
        let findings = rules_only(&content, "Never touch the network.");
        assert_eq!(findings.len(), 1);
        assert_eq!(findings[0].severity, "warning");
        assert_eq!(findings[0].rule, "assumptions-no-completion");
    }

    #[test]
    fn section_order_and_missing_section_are_errors() {
        let content = format!(
            "{}\n\n- a\n\n{}\n\n- b\n\n{}\n\n- c\n\n{}\n\n- d\n",
            REQUIRED_SECTIONS[1],
            REQUIRED_SECTIONS[0],
            REQUIRED_SECTIONS[2],
            REQUIRED_SECTIONS[3]
        );
        let findings = rules_only(&content, "");
        assert!(findings.iter().any(|f| f.rule == "sections" && f.hint.contains("out of the required order")));
        assert!(findings.iter().any(|f| f.rule == "sections" && f.hint.contains("Missing required section")));
        assert!(findings.iter().any(|f| f.rule == "nonempty-sections"));
    }

    #[test]
    fn facade_checks_catch_chinese_in_facade_positions() {
        let mut findings = Vec::new();
        validate_facade(
            "README.md",
            "README.md",
            &[
                "# \u{4E2D}\u{6587}\u{6807}\u{9898}",
                "Description: \u{4E2D}\u{6587}\u{63CF}\u{8FF0}",
                "Topics: \u{4E2D}\u{6587}",
            ],
            &mut findings,
        );
        assert_eq!(findings.len(), 3);
        assert!(findings.iter().all(|f| f.rule == "english-facade" && f.severity == "error"));

        let mut code_findings = Vec::new();
        validate_facade(
            "src/lib.rs",
            "lib.rs",
            &["// \u{4E2D}\u{6587}\u{6CE8}\u{91CA}", "let x = 1;"],
            &mut code_findings,
        );
        assert_eq!(code_findings.len(), 1);
        assert!(code_findings[0].hint.contains("comment"));
    }

    #[test]
    fn escaping_helpers_produce_ascii_unicode_escapes() {
        assert_eq!(escape_non_ascii("\u{5DF2}"), "\\u5DF2");
        assert_eq!(json_escape("a\"b\\c"), "a\\\"b\\\\c");
        assert_eq!(json_escape("\u{4E2D}\u{6587}"), "\\u4E2D\\u6587");
        assert!(escape_non_ascii("\u{5DF2} verified \u{8BE5}\u{5047}\u{8BBE}").is_ascii());
    }

    #[test]
    fn skip_directory_list_is_exact() {
        for dir in [".git", "node_modules", "dist", "build", "target", ".undostack"] {
            assert!(is_skipped_dir(dir));
        }
        assert!(!is_skipped_dir("tests"));
    }

    #[test]
    fn completion_words_require_whole_word_match() {
        assert_eq!(find_completion_word("- verified"), Some("verified"));
        assert_eq!(find_completion_word("- VERIFIED."), Some("verified"));
        assert_eq!(find_completion_word("- unverified"), None);
        assert_eq!(find_completion_word("- done"), Some("done"));
        assert_eq!(find_completion_word("- passed"), Some("passed"));
        assert_eq!(find_completion_word("- confirmed"), Some("confirmed"));
        assert_eq!(find_completion_word("- fixed"), Some("fixed"));
    }

    #[test]
    fn root_scan_does_not_flag_source_or_blank_template() {
        let root = fixture(".");
        let (code, out, err) = invoke(&[&root]);
        assert_eq!(code, 1);
        assert!(err.is_empty());
        assert!(out.is_ascii());
        assert!(!out.contains("src/main.rs"), "source file misread as a card");
        assert!(!out.contains("HANDOFF.template.md"), "blank template misread as a card");
        assert!(out.contains("tests/dirty/"));
    }

    #[test]
    fn card_detection_is_markdown_only_and_fence_aware() {
        let source = "const TEMPLATE: &str = \"## Verified\\n\";\n";
        assert!(!is_card_candidate("main.rs", &parse_sections(&source.lines().collect::<Vec<_>>())));
        let fenced = "```md\n## Verified\n```\n";
        assert!(!is_card_candidate("notes.md", &parse_sections(&fenced.lines().collect::<Vec<_>>())));
        let real = "## Verified\n\n- fact\n";
        assert!(is_card_candidate("HANDOFF.md", &parse_sections(&real.lines().collect::<Vec<_>>())));
        assert!(is_template("HANDOFF.template.md", ""));
        assert!(is_template("blank.md", "<copy each line of constraints.md verbatim>"));
    }

    #[test]
    fn facade_detection_avoids_string_literal_false_positive() {
        assert!(!has_chinese_in_comment("let url = \"http://\u{4E2D}\u{6587}\";", false));
        assert!(has_chinese_in_comment("let url = \"http://x.com\"; // \u{4E2D}\u{6587}", false));
        let mut findings = Vec::new();
        validate_facade(
            "README.md",
            "README.md",
            &["[badge]: https://example.invalid", "# \u{4E2D}\u{6587}"],
            &mut findings,
        );
        assert_eq!(findings.len(), 1);
        assert_eq!(findings[0].line, 2);
    }

    #[test]
    fn empty_bullet_does_not_satisfy_do_not_touch() {
        let content = format!(
            "{}\n\n- a\n\n{}\n\n- b\n\n{}\n\nNever touch the network.\n\n{}\n\n- do one thing\n\n{}\n\n- \n",
            REQUIRED_SECTIONS[0],
            REQUIRED_SECTIONS[1],
            REQUIRED_SECTIONS[2],
            REQUIRED_SECTIONS[3],
            REQUIRED_SECTIONS[4]
        );
        let findings = rules_only(&content, "Never touch the network.");
        assert_eq!(findings.len(), 1);
        assert_eq!(findings[0].rule, "nonempty-sections");
    }

    #[test]
    fn option_terminator_accepts_leading_dash_path() {
        let root = fixture("tests/clean");
        let (code, out, err) = invoke(&["--", &root]);
        assert_eq!(code, 0);
        assert!(err.is_empty());
        assert_eq!(out, "OK: no issues found\n");
    }
}
