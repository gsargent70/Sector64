//! Man pages and shell completions for the command-line tools, made from
//! CLI.md, so the reference stays the one place to write them.
//!
//! Each tool's section of CLI.md (`### `s64ls` — list a disk or archive`)
//! gives its man page: the heading its NAME, the first code block its
//! SYNOPSIS, the rest its DESCRIPTION, and the Conventions section is in
//! every page. The synopsis also gives the completions: its options (and
//! which take a value, and which values), and its subcommands.
//!
//! The made files are kept in `packaging/man` and `packaging/completions`,
//! and this test fails when they're not what CLI.md makes now. After
//! changing CLI.md, make them again with
//!
//! ```sh
//! SECTOR64_BLESS=1 cargo test --test cli_docs
//! ```
//!
//! It also checks that each tool's `--help` names every option its
//! synopsis does, that `groff` reads the man pages without a warning, and
//! that `bash` accepts the bash completions and they complete.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::Command;

const TOOLS: [&str; 15] = [
    "s64ls",
    "s64extract",
    "s64val",
    "s64basic",
    "s64cmp",
    "s64find",
    "s64cat",
    "s64conv",
    "s64write",
    "s64pack",
    "s64arc",
    "s64lha",
    "s64wr3",
    "s64cvt",
    "s64tap",
];

const HEADER: &str = "Generated from CLI.md by tests/cli_docs.rs; edit CLI.md, then run \
                      SECTOR64_BLESS=1 cargo test --test cli_docs";

/// One tool's section of CLI.md.
struct Section {
    tool: String,
    about: String,
    synopsis: Vec<String>,
    /// The markdown after the synopsis.
    body: Vec<String>,
}

/// An option a synopsis names.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Opt {
    /// As written: `--json`, `-o`.
    name: String,
    value: Value,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Value {
    /// A flag.
    None,
    /// The next word, a file (`-o <out>`).
    File,
    /// The next word, anything (`--max N`).
    Word,
    /// `--load=HEX`.
    Joined,
    /// `--dialect=v2|7.0|simons`, or with `[=…]` the value is optional.
    Choices { list: Vec<String>, optional: bool },
}

fn read_cli_md() -> String {
    std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("CLI.md")).unwrap()
}

/// The tools' sections, and the Conventions section's markdown.
fn sections(md: &str) -> (Vec<Section>, Vec<String>) {
    let lines: Vec<&str> = md.lines().collect();
    let mut out = Vec::new();
    let mut conventions = Vec::new();
    let mut i = 0;
    while i < lines.len() {
        let line = lines[i];
        if line == "## Conventions" {
            i += 1;
            while i < lines.len() && !lines[i].starts_with('#') && lines[i] != "---" {
                conventions.push(lines[i].to_string());
                i += 1;
            }
            continue;
        }
        let Some(rest) = line.strip_prefix("### `") else {
            i += 1;
            continue;
        };
        let (tool, about) = rest.split_once("` — ").expect("### `tool` — about");
        i += 1;
        while lines[i].trim().is_empty() {
            i += 1;
        }
        assert!(lines[i].starts_with("```"), "{tool}: synopsis block first");
        i += 1;
        let mut synopsis = Vec::new();
        while !lines[i].starts_with("```") {
            synopsis.push(lines[i].to_string());
            i += 1;
        }
        i += 1;
        let mut body = Vec::new();
        while i < lines.len()
            && !lines[i].starts_with("## ")
            && !lines[i].starts_with("### ")
            && lines[i] != "---"
        {
            body.push(lines[i].to_string());
            i += 1;
        }
        out.push(Section {
            tool: tool.to_string(),
            about: about.to_string(),
            synopsis,
            body,
        });
    }
    (out, conventions)
}

/// A synopsis line without the remark some have after it (two or more
/// spaces after the last argument, as `s64cvt`'s do).
fn usage_part(line: &str) -> &str {
    let mut end = line.len();
    for (i, _) in line.match_indices("   ") {
        let rest = line[i..].trim_start();
        if !rest.starts_with(['<', '[', '-']) {
            end = i;
            break;
        }
    }
    line[..end].trim_end()
}

/// The options a synopsis names, each once, in order.
fn options(synopsis: &[String]) -> Vec<Opt> {
    let mut out: Vec<Opt> = Vec::new();
    for line in synopsis {
        let s = usage_part(line);
        let b = s.as_bytes();
        let mut i = 0;
        while i < b.len() {
            let starts = b[i] == b'-' && (i == 0 || matches!(b[i - 1], b' ' | b'['));
            if !starts {
                i += 1;
                continue;
            }
            let mut j = i;
            while j < b.len() && (b[j].is_ascii_alphanumeric() || b[j] == b'-') {
                j += 1;
            }
            let name = s[i..j].to_string();
            let value = if s[j..].starts_with("[=") {
                let end = j + s[j..].find(']').unwrap();
                let list = s[j + 2..end].split('|').map(String::from).collect();
                j = end + 1;
                Value::Choices {
                    list,
                    optional: true,
                }
            } else if s[j..].starts_with('=') {
                let end = j + s[j..].find([']', ' ']).unwrap_or(s.len() - j);
                let v = &s[j + 1..end];
                j = end;
                if v.contains('|') {
                    Value::Choices {
                        list: v.split('|').map(String::from).collect(),
                        optional: false,
                    }
                } else {
                    Value::Joined
                }
            } else if s[j..].starts_with(' ') && !s[j + 1..].starts_with(['[', '|', '-', '<']) {
                // `--max N`, `-o out`
                Value::Word
            } else if s[j..].starts_with(" <") && s[..i].ends_with('[') {
                // `[-o <out>]`: the value is inside the option's brackets.
                let arg = &s[j + 2..j + s[j..].find('>').unwrap()];
                if arg.contains("out") || arg.contains("file") {
                    Value::File
                } else {
                    Value::Word
                }
            } else {
                Value::None
            };
            let value = match value {
                Value::Word if s[j..].trim_start().starts_with("out") => Value::File,
                v => v,
            };
            if !out.iter().any(|o| o.name == name) {
                out.push(Opt { name, value });
            }
            i = j;
        }
    }
    out
}

/// The subcommands a synopsis names (`s64write format …`), in order.
fn subcommands(tool: &str, synopsis: &[String]) -> Vec<String> {
    let mut out = Vec::new();
    for line in synopsis {
        let mut words = line.split_whitespace();
        assert_eq!(words.next(), Some(tool), "{line}");
        if let Some(w) = words.next() {
            if w.chars().all(|c| c.is_ascii_lowercase()) && !out.contains(&w.to_string()) {
                out.push(w.to_string());
            }
        }
    }
    out
}

// --- man pages -------------------------------------------------------------

/// Text escaped for roff: backslashes, hyphens, characters past ASCII, and
/// a line that would start with a control character.
fn roff_escape(s: &str) -> String {
    let s = roff_chars(s);
    if s.starts_with('.') || s.starts_with('\'') {
        format!("\\&{s}")
    } else {
        s
    }
}

/// [`roff_escape`] without the line-start rule, for text inside a line.
fn roff_chars(s: &str) -> String {
    let s = s.replace('\\', "\\e").replace('-', "\\-");
    // Anything past ASCII by its Unicode name, which groff and mandoc read.
    s.chars()
        .map(|c| match c {
            '—' => "\\(em".to_string(),
            c if c.is_ascii() => c.to_string(),
            c => format!("\\[u{:04X}]", c as u32),
        })
        .collect()
}

/// Markdown inline markup as roff: `code` and **bold** in bold, links as
/// their text.
fn inline(s: &str) -> String {
    let mut out = String::new();
    let mut rest = s;
    while !rest.is_empty() {
        if let Some(r) = rest.strip_prefix('`') {
            if let Some(end) = r.find('`') {
                out.push_str(&format!("\\fB{}\\fR", roff_chars(&r[..end])));
                rest = &r[end + 1..];
                continue;
            }
        }
        if let Some(r) = rest.strip_prefix("**") {
            if let Some(end) = r.find("**") {
                out.push_str(&format!("\\fB{}\\fR", inline(&r[..end])));
                rest = &r[end + 2..];
                continue;
            }
        }
        if let Some(r) = rest.strip_prefix('[') {
            if let (Some(close), true) = (r.find("]("), true) {
                if let Some(end) = r[close..].find(')') {
                    out.push_str(&inline(&r[..close]));
                    rest = &r[close + end + 1..];
                    continue;
                }
            }
        }
        let c = rest.chars().next().unwrap();
        out.push_str(&roff_chars(&c.to_string()));
        rest = &rest[c.len_utf8()..];
    }
    out
}

/// Markdown (paragraphs, bullet lists, fenced code) as man(7) roff.
fn markdown_to_roff(md: &[String]) -> String {
    let mut out = String::new();
    let mut i = 0;
    let mut para: Vec<String> = Vec::new();
    let flush = |para: &mut Vec<String>, out: &mut String, bullet: bool| {
        if para.is_empty() {
            return;
        }
        out.push_str(if bullet { ".IP \\(bu 2\n" } else { ".PP\n" });
        let text = inline(&para.join(" "));
        let text = if text.starts_with('.') || text.starts_with('\'') {
            format!("\\&{text}")
        } else {
            text
        };
        out.push_str(&text);
        out.push('\n');
        para.clear();
    };
    let mut bullet = false;
    while i < md.len() {
        let line = &md[i];
        if line.starts_with("```") {
            flush(&mut para, &mut out, bullet);
            bullet = false;
            out.push_str(".PP\n.RS 4\n.nf\n");
            i += 1;
            while i < md.len() && !md[i].starts_with("```") {
                out.push_str(&roff_escape(&md[i]));
                out.push('\n');
                i += 1;
            }
            out.push_str(".fi\n.RE\n");
            i += 1;
            continue;
        }
        if line.trim().is_empty() {
            flush(&mut para, &mut out, bullet);
            bullet = false;
        } else if let Some(item) = line.strip_prefix("- ") {
            flush(&mut para, &mut out, bullet);
            bullet = true;
            para.push(item.trim().to_string());
        } else {
            para.push(line.trim().to_string());
        }
        i += 1;
    }
    flush(&mut para, &mut out, bullet);
    out
}

fn man_page(sec: &Section, all: &[Section], conventions: &[String]) -> String {
    let mut out = format!(".\\\" {HEADER}\n");
    out.push_str(&format!(
        ".TH {} 1 \"\" \"Sector64\" \"Sector64 command-line tools\"\n",
        sec.tool.to_uppercase()
    ));
    out.push_str(&format!(
        ".SH NAME\n{} \\- {}\n",
        sec.tool,
        roff_escape(&sec.about)
    ));
    out.push_str(".SH SYNOPSIS\n.nf\n");
    for l in &sec.synopsis {
        out.push_str(&roff_escape(l));
        out.push('\n');
    }
    out.push_str(".fi\n.SH DESCRIPTION\n");
    out.push_str(&markdown_to_roff(&sec.body));
    out.push_str(".SH CONVENTIONS\n");
    out.push_str(&markdown_to_roff(conventions));
    out.push_str(".SH SEE ALSO\n");
    let others: Vec<String> = all
        .iter()
        .filter(|s| s.tool != sec.tool)
        .map(|s| format!("\\fB{}\\fR(1)", s.tool))
        .collect();
    out.push_str(&others.join(",\n"));
    out.push_str(",\n\\fBsector64\\-gui\\fR, and CLI.md in the Sector64 documentation.\n");
    out
}

// --- completions -----------------------------------------------------------

fn bash_completion(sec: &Section) -> String {
    let opts = options(&sec.synopsis);
    let subs = subcommands(&sec.tool, &sec.synopsis);
    let f = sec.tool.replace('-', "_");
    let mut words: Vec<String> = Vec::new();
    let mut prev_cases = String::new();
    for o in &opts {
        match &o.value {
            Value::Choices { list, optional } => {
                if *optional {
                    words.push(o.name.clone());
                }
                words.extend(list.iter().map(|v| format!("{}={v}", o.name)));
            }
            Value::Joined => words.push(format!("{}=", o.name)),
            Value::File => {
                words.push(o.name.clone());
                prev_cases.push_str(&format!(
                    "        {})\n            local IFS=$'\\n'; COMPREPLY=($(compgen -f -- \"$cur\"))\n            return\n            ;;\n",
                    o.name
                ));
            }
            Value::Word => {
                words.push(o.name.clone());
                prev_cases.push_str(&format!(
                    "        {})\n            return\n            ;;\n",
                    o.name
                ));
            }
            Value::None => words.push(o.name.clone()),
        }
    }
    words.extend(["-h", "--help", "-V", "--version"].map(String::from));
    let mut out = format!(
        "# bash completion for {}. {HEADER}\n\n_{f}() {{\n",
        sec.tool
    );
    // Bash 3.2 (macOS's own) has no mapfile, so the replies are split into
    // an array; for file names IFS is a newline first, so a name with
    // spaces stays one word.
    out.push_str("    local cur=${COMP_WORDS[COMP_CWORD]}\n");
    if !prev_cases.is_empty() {
        out.push_str("    local prev=${COMP_WORDS[COMP_CWORD-1]}\n    case $prev in\n");
        out.push_str(&prev_cases);
        out.push_str("    esac\n");
    }
    if !subs.is_empty() {
        out.push_str(&format!(
            "    if [[ $COMP_CWORD -eq 1 ]]; then\n        COMPREPLY=($(compgen -W \"{} -h --help -V --version\" -- \"$cur\"))\n        return\n    fi\n",
            subs.join(" ")
        ));
    }
    out.push_str(&format!(
        "    if [[ $cur == -* ]]; then\n        COMPREPLY=($(compgen -W \"{}\" -- \"$cur\"))\n        return\n    fi\n",
        words.join(" ")
    ));
    out.push_str("    local IFS=$'\\n'; COMPREPLY=($(compgen -f -- \"$cur\"))\n}\n");
    out.push_str(&format!(
        "complete -o filenames -o bashdefault -F _{f} {}\n",
        sec.tool
    ));
    out
}

fn zsh_completion(sec: &Section) -> String {
    let opts = options(&sec.synopsis);
    let subs = subcommands(&sec.tool, &sec.synopsis);
    let mut specs: Vec<String> = Vec::new();
    for o in &opts {
        specs.push(match &o.value {
            Value::None => format!("'{}'", o.name),
            Value::File => format!("'{}:file:_files'", o.name),
            Value::Word => format!("'{}:value: '", o.name),
            Value::Joined => format!("'{}=:value: '", o.name),
            Value::Choices { list, optional } => format!(
                "'{}={}:value:({})'",
                o.name,
                if *optional { "-:" } else { "" },
                list.join(" ")
            ),
        });
    }
    specs.push("'(- *)'{-h,--help}'[show what it is for and its usage]'".into());
    specs.push("'(- *)'{-V,--version}'[show its version]'".into());
    if !subs.is_empty() {
        specs.push(format!("'1:command:({})'", subs.join(" ")));
    }
    specs.push("'*:file:_files'".into());
    let mut out = format!("#compdef {}\n# {HEADER}\n\n_arguments -s \\\n", sec.tool);
    out.push_str(
        &specs
            .iter()
            .map(|s| format!("  {s}"))
            .collect::<Vec<_>>()
            .join(" \\\n"),
    );
    out.push('\n');
    out
}

fn fish_completion(sec: &Section) -> String {
    let t = &sec.tool;
    let opts = options(&sec.synopsis);
    let subs = subcommands(t, &sec.synopsis);
    let mut out = format!("# fish completion for {t}. {HEADER}\n\n");
    out.push_str(&format!(
        "complete -c {t} -s h -l help -d 'Show what it is for and its usage'\n\
         complete -c {t} -s V -l version -d 'Show its version'\n"
    ));
    if !subs.is_empty() {
        out.push_str(&format!(
            "complete -c {t} -n __fish_use_subcommand -f -a '{}'\n",
            subs.join(" ")
        ));
    }
    for o in &opts {
        let flag = match o.name.strip_prefix("--") {
            Some(long) => format!("-l {long}"),
            None => format!("-s {}", &o.name[1..]),
        };
        let tail = match &o.value {
            Value::None => String::new(),
            Value::File => " -r -F".into(),
            Value::Word | Value::Joined => " -x".into(),
            Value::Choices { list, .. } => format!(" -x -a '{}'", list.join(" ")),
        };
        out.push_str(&format!("complete -c {t} {flag}{tail}\n"));
    }
    out
}

/// Every made file, by its path under the crate.
fn generate() -> BTreeMap<PathBuf, String> {
    let (secs, conventions) = sections(&read_cli_md());
    let names: Vec<&str> = secs.iter().map(|s| s.tool.as_str()).collect();
    assert_eq!(names, TOOLS, "CLI.md's tool sections");
    let mut out = BTreeMap::new();
    for s in &secs {
        let t = &s.tool;
        out.insert(
            PathBuf::from(format!("packaging/man/{t}.1")),
            man_page(s, &secs, &conventions),
        );
        out.insert(
            PathBuf::from(format!("packaging/completions/bash/{t}")),
            bash_completion(s),
        );
        out.insert(
            PathBuf::from(format!("packaging/completions/zsh/_{t}")),
            zsh_completion(s),
        );
        out.insert(
            PathBuf::from(format!("packaging/completions/fish/{t}.fish")),
            fish_completion(s),
        );
    }
    out
}

#[test]
fn man_pages_and_completions_are_what_cli_md_makes() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let made = generate();
    if std::env::var_os("SECTOR64_BLESS").is_some() {
        for (path, text) in &made {
            let p = root.join(path);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(&p, text).unwrap();
        }
        eprintln!("wrote {} files", made.len());
        return;
    }
    let stale: Vec<String> = made
        .iter()
        .filter(|(path, text)| {
            std::fs::read_to_string(root.join(path)).ok().as_ref() != Some(*text)
        })
        .map(|(path, _)| path.display().to_string())
        .collect();
    assert!(
        stale.is_empty(),
        "out of date with CLI.md (run SECTOR64_BLESS=1 cargo test --test cli_docs): {stale:?}"
    );
}

#[test]
fn synopses_parse_into_options_and_subcommands() {
    let (secs, _) = sections(&read_cli_md());
    let get = |t: &str| secs.iter().find(|s| s.tool == t).unwrap();
    let names = |t: &str| -> Vec<String> {
        options(&get(t).synopsis)
            .into_iter()
            .map(|o| o.name)
            .collect()
    };
    assert_eq!(
        names("s64ls"),
        ["--json", "--petscii", "--partitions", "--partition", "-r"]
    );
    assert_eq!(names("s64find"), ["--hex", "-l", "--max", "--json", "-r"]);
    let find = options(&get("s64find").synopsis);
    assert_eq!(find[2].value, Value::Word);
    let ex = options(&get("s64extract").synopsis);
    assert_eq!(
        ex[0],
        Opt {
            name: "--list".into(),
            value: Value::Choices {
                list: ["v2", "3.5", "4.0", "7.0", "simons"]
                    .map(String::from)
                    .to_vec(),
                optional: true
            }
        }
    );
    let basic = options(&get("s64basic").synopsis);
    assert!(matches!(
        &basic[0].value,
        Value::Choices {
            optional: false,
            ..
        }
    ));
    assert_eq!(basic[1].value, Value::Joined);
    let val = options(&get("s64val").synopsis);
    let o = val.iter().find(|o| o.name == "-o").unwrap();
    assert_eq!(o.value, Value::File);
    assert!(val
        .iter()
        .any(|o| o.name == "--repair" && o.value == Value::None));
    assert_eq!(
        subcommands("s64arc", &get("s64arc").synopsis),
        ["list", "extract"]
    );
    assert_eq!(subcommands("s64write", &get("s64write").synopsis).len(), 17);
    assert!(subcommands("s64cvt", &get("s64cvt").synopsis).is_empty());
    assert!(
        options(&get("s64cvt").synopsis).is_empty(),
        "its remarks aren't options"
    );
}

/// Each tool's `--help` names every option and subcommand its synopsis in
/// CLI.md does, so the two say the same; `--version` gives the version.
#[test]
fn help_names_what_the_reference_does() {
    let (secs, _) = sections(&read_cli_md());
    let bin_dir = Path::new(env!("CARGO_BIN_EXE_s64ls"))
        .parent()
        .unwrap()
        .to_path_buf();
    for s in &secs {
        let exe = bin_dir.join(format!("{}{}", s.tool, std::env::consts::EXE_SUFFIX));
        let o = Command::new(&exe).arg("--help").output().unwrap();
        assert_eq!(o.status.code(), Some(0), "{}", s.tool);
        let help = String::from_utf8(o.stdout).unwrap();
        assert!(
            help.starts_with(&format!("{} — {}\n", s.tool, s.about)),
            "{}: {help}",
            s.tool
        );
        for opt in options(&s.synopsis) {
            assert!(
                help.contains(&opt.name),
                "{}: --help lacks {}",
                s.tool,
                opt.name
            );
        }
        for sub in subcommands(&s.tool, &s.synopsis) {
            assert!(
                help.contains(&format!(" {sub} ")),
                "{}: --help lacks {sub}",
                s.tool
            );
        }
        let o = Command::new(&exe).arg("-V").output().unwrap();
        assert_eq!(
            String::from_utf8(o.stdout).unwrap(),
            format!("{} {}\n", s.tool, env!("CARGO_PKG_VERSION"))
        );
    }
}

/// `groff` reads every man page without a warning. Skipped without it.
#[test]
fn groff_reads_the_man_pages_cleanly() {
    if Command::new("groff").arg("-v").output().is_err() {
        eprintln!("skipping: groff not found");
        return;
    }
    for (path, text) in generate() {
        if !path.starts_with("packaging/man") {
            continue;
        }
        let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("cli_docs");
        std::fs::create_dir_all(&dir).unwrap();
        let p = dir.join(path.file_name().unwrap());
        std::fs::write(&p, &text).unwrap();
        let o = Command::new("groff")
            .args(["-man", "-ww", "-z", "-Tutf8"])
            .arg(&p)
            .output()
            .unwrap();
        let err = String::from_utf8_lossy(&o.stderr);
        assert!(
            o.status.success() && err.is_empty(),
            "{}: {err}",
            path.display()
        );
    }
}

/// `bash` loads each completion and it completes: options after a dash,
/// subcommands first, and a value word left alone. They keep to bash 3.2,
/// which macOS has.
#[test]
fn bash_completions_complete() {
    let (secs, _) = sections(&read_cli_md());
    let mut script = String::new();
    for s in &secs {
        let c = bash_completion(s);
        // macOS's own bash is 3.2: nothing from bash 4.
        for newer in ["mapfile", "readarray", "declare -A", ",,}", "^^}"] {
            assert!(!c.contains(newer), "{}: {newer} needs bash 4", s.tool);
        }
        script.push_str(&c);
    }
    script.push_str(
        r#"
try() { COMP_WORDS=("$@"); COMP_CWORD=$((${#COMP_WORDS[@]} - 1)); COMPREPLY=(); "_$1"; echo "$1|${COMP_WORDS[*]: -1}|${COMPREPLY[*]}"; }
try s64ls --j
try s64find --max ""
try s64write ""
try s64write d
try s64extract --list=
try s64basic --di
"#,
    );
    let o = Command::new("bash")
        .arg("-c")
        .arg(&script)
        .output()
        .unwrap();
    let out = String::from_utf8_lossy(&o.stdout);
    let err = String::from_utf8_lossy(&o.stderr);
    assert!(o.status.success() && err.is_empty(), "{err}");
    let lines: Vec<&str> = out.lines().collect();
    assert_eq!(lines[0], "s64ls|--j|--json");
    assert_eq!(lines[1], "s64find||", "nothing to offer for --max's number");
    assert!(
        lines[2].starts_with("s64write||format add delete"),
        "{}",
        lines[2]
    );
    assert_eq!(lines[3], "s64write|d|delete deleted");
    assert_eq!(
        lines[5],
        "s64basic|--di|--dialect=v2 --dialect=3.5 --dialect=4.0 --dialect=7.0 --dialect=simons"
    );
}

/// Whether `prog` runs here; the zsh and fish tests skip (not fail) without
/// it.
fn have(prog: &str) -> bool {
    Command::new(prog).arg("--version").output().is_ok()
}

/// The words zsh's completion has to offer, in its words: `init` turns
/// zsh's own completion on, and has every match printed instead of shown;
/// `cap` types `words` and a Tab into an interactive zsh on a pseudo-
/// terminal (zsh's `zpty`, as zsh's own tests do), then picks the matches
/// out of what it prints.
const ZSH_INIT: &str = r#"PROMPT=''
autoload -U compinit; compinit -u -D
_cap_words=()
compadd() { local -a _tmp; builtin compadd -O _tmp "$@"; _cap_words+=($_tmp); builtin compadd "$@"; }
_cap() { compstate[insert]=''; compstate[list]=''; local i; for i in $_cap_words; do print -rn -- "@@MATCH:$i"; done; print -r -- "@@DONE:"; }
comppostfuncs=(_cap)
bindkey '^I' complete-word
"#;
const ZSH_CAP: &str = r#"zmodload zsh/zpty
zpty z zsh -f -i
zpty -w z "fpath=($1 \$fpath); source $2"
zpty -w -n z "$3"$'\t'
local out chunk i
for i in {1..200}; do
  zpty -rt z chunk && out+=$chunk || sleep 0.05
  [[ $out == *DONE:* ]] && break
done
zpty -d z
local -a m
m=(${(u)${(M)${(s:@@:)out}:#MATCH:*}#MATCH:})
print -r -- "${(j: :)m}"
"#;

/// zsh loads each completion and it completes: options after a dash,
/// subcommands first, a value list after `=`, and nothing offered for a
/// number. Skipped when `zsh` isn't installed.
#[test]
fn zsh_completions_complete() {
    if !have("zsh") {
        eprintln!("skipped: zsh isn't installed");
        return;
    }
    let dir = std::env::temp_dir().join(format!("s64-zsh-{}", std::process::id()));
    let fns = dir.join("functions");
    std::fs::create_dir_all(&fns).unwrap();
    let (secs, _) = sections(&read_cli_md());
    for s in &secs {
        std::fs::write(fns.join(format!("_{}", s.tool)), zsh_completion(s)).unwrap();
    }
    std::fs::write(dir.join("init.zsh"), ZSH_INIT).unwrap();
    std::fs::write(dir.join("cap.zsh"), ZSH_CAP).unwrap();
    let complete = |words: &str| {
        let o = Command::new("zsh")
            .arg("-f")
            .arg(dir.join("cap.zsh"))
            .arg(&fns)
            .arg(dir.join("init.zsh"))
            .arg(words)
            .output()
            .unwrap();
        assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
        String::from_utf8_lossy(&o.stdout).trim().to_string()
    };
    let cases = [
        ("s64ls --j", "--json"),
        ("s64write d", "delete deleted"),
        ("s64basic --dialect=", "v2 3.5 4.0 7.0 simons"),
        ("s64extract --asm=", "64tass acme"),
        ("s64find --max ", ""),
    ];
    let mut got = Vec::new();
    for (words, want) in cases {
        got.push((words, complete(words), want));
    }
    let first = complete("s64write ");
    let _ = std::fs::remove_dir_all(&dir);
    for (words, out, want) in got {
        assert_eq!(out, want, "zsh completing {words:?}");
    }
    assert!(first.starts_with("format add delete"), "{first}");
}

/// fish loads each completion and it completes, as for zsh. Skipped when
/// `fish` isn't installed.
#[test]
fn fish_completions_complete() {
    if !have("fish") {
        eprintln!("skipped: fish isn't installed");
        return;
    }
    let (secs, _) = sections(&read_cli_md());
    let mut script = String::new();
    for s in &secs {
        script.push_str(&fish_completion(s));
    }
    for words in [
        "s64ls --j",
        "s64write d",
        "s64basic --dialect=",
        "s64extract --asm=",
        "s64write ",
    ] {
        script.push_str(&format!(
            "echo (complete -C '{words}' | string split -f1 \\t | string join ' ')\n"
        ));
    }
    let o = Command::new("fish")
        .args(["--no-config", "-c", &script])
        .output()
        .unwrap();
    let err = String::from_utf8_lossy(&o.stderr);
    assert!(o.status.success() && err.is_empty(), "{err}");
    let out = String::from_utf8_lossy(&o.stdout);
    let lines: Vec<&str> = out.lines().collect();
    assert_eq!(lines[0], "--json");
    assert_eq!(lines[1], "delete deleted");
    assert_eq!(
        lines[2],
        "--dialect=3.5 --dialect=4.0 --dialect=7.0 --dialect=simons --dialect=v2"
    );
    assert_eq!(lines[3], "--asm=64tass --asm=acme");
    assert!(
        lines[4].contains("format") && lines[4].contains("undelete"),
        "{}",
        lines[4]
    );
}
