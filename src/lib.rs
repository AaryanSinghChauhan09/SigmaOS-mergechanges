#![forbid(unsafe_code)]
//! mergechanges-compatible merger for `.changes` files — a faithful
//! port of the devscripts bash script, including its awk/sed/grep
//! pipeline semantics and `set -e` failure modes.

use std::fs;
use std::io::{self, Write};
use std::path::Path;
use std::process::{Command, Stdio};

const USAGE: &str = "Usage: mergechanges [-h|--help|--version] [-d] [-S|--source] [-i|--indep] [-f] <file1> <file2> [<file> ...]";

fn usage_text(prog: &str) -> String {
    format!(
        "Usage: {prog} [-h|--help|--version] [-d] [-S|--source] [-i|--indep] [-f] <file1> <file2> [<file> ...]\n  Merge the changes files <file1>, <file2>, ....  Output on stdout\n  unless -f option given, in which case, output to\n  <package>_<version>_multi.changes in the same directory as <file1>.\n  If -i is given, only source and architecture-independent packages\n  are included in the output.\n  If -S is given, only the source package is included in the output.\n"
    )
}

fn version_text(prog: &str) -> String {
    format!(
        "This is {prog}, from the Debian devscripts package, version 2.23.7ubuntu0.2\nThis code is copyright (C) 2002 Gergely Nagy <algernon@debian.org>\nChanges copyright 2002 by Julian Gilbey <jdg@debian.org>\nThis program comes with ABSOLUTELY NO WARRANTY.\nYou are free to redistribute this code under the terms of the\nGNU General Public License, version 2 or later.\n"
    )
}

// ---------- deb822 control parsing (Dpkg::Control, first paragraph) ----

/// Parse the first paragraph of a `.changes` file the way
/// `Dpkg::Control->load(type => CTRL_FILE_CHANGES)` does: a leading
/// `-----BEGIN PGP SIGNED MESSAGE-----` armor header is skipped through
/// the first blank line; the first paragraph (up to a blank line)
/// supplies the fields. Continuation lines lose exactly one leading
/// space; field values keep embedded newlines.
fn parse_control(text: &str) -> Vec<(String, String)> {
    let mut lines: Vec<&str> = text.lines().collect();
    if lines.first() == Some(&"-----BEGIN PGP SIGNED MESSAGE-----") {
        // Skip armor header through the first blank line.
        let mut i = 0;
        while i < lines.len() {
            let blank = lines[i].is_empty();
            i += 1;
            if blank {
                break;
            }
        }
        lines = lines[i..].to_vec();
    }
    let mut fields: Vec<(String, String)> = Vec::new();
    let mut cur: Option<usize> = None;
    for line in lines {
        if line.is_empty() {
            break; // end of first paragraph
        }
        if let Some(rest) = line.strip_prefix(' ') {
            // Continuation: strip exactly one leading space.
            if let Some(idx) = cur {
                fields[idx].1.push('\n');
                fields[idx].1.push_str(rest);
            }
            continue;
        }
        // Field header: "Name: value" or "Name:" (empty value).
        if let Some(pos) = line.find(':') {
            let name = &line[..pos];
            if !name.is_empty() && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-') {
                let mut value = line[pos + 1..].to_string();
                if let Some(stripped) = value.strip_prefix(' ') {
                    value = stripped.to_string();
                }
                fields.push((name.to_string(), value));
                cur = Some(fields.len() - 1);
                continue;
            }
        }
        // Unparseable line: Dpkg::Control would fail; treat as end.
        break;
    }
    fields
}

fn field_value(text: &str, field: &str) -> Option<String> {
    parse_control(text)
        .into_iter()
        .find(|(n, _)| n == field)
        .map(|(_, v)| v)
}

/// get_field: for each file, print the field value (if defined) plus a
/// newline — concatenated in argument order.
fn get_field(field: &str, files: &[String]) -> String {
    let mut out = String::new();
    for f in files {
        if let Ok(text) = fs::read_to_string(f) {
            if let Some(v) = field_value(&text, field) {
                out.push_str(&v);
                out.push('\n');
            }
        }
    }
    out
}

// ---------- text pipeline helpers (tr/sort/grep/sed/awk/uniq) ---------

/// `tr ' ' '\n'`: every space becomes a newline.
fn tr_space_nl(s: &str) -> String {
    s.replace(' ', "\n")
}

/// `tr '\n' ' '`: every newline becomes a space.
fn tr_nl_space(s: &str) -> String {
    s.replace('\n', " ")
}

fn split_lines(s: &str) -> Vec<String> {
    // awk-style records: a trailing newline does not create an empty
    // final record.
    if s.is_empty() {
        return Vec::new();
    }
    let mut v: Vec<String> = s.split('\n').map(|x| x.to_string()).collect();
    if s.ends_with('\n') {
        v.pop();
    }
    v
}

/// `sort -u` via the system sort for identical locale collation.
fn sort_u(input: &str) -> Vec<String> {
    let lines = split_lines(input);
    if lines.is_empty() {
        return Vec::new();
    }
    let mut child = Command::new("sort")
        .arg("-u")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .expect("spawn sort");
    {
        let mut stdin = child.stdin.take().unwrap();
        for l in &lines {
            let _ = writeln!(stdin, "{}", l);
        }
    }
    let out = child.wait_with_output().expect("wait sort");
    String::from_utf8_lossy(&out.stdout)
        .lines()
        .map(|s| s.to_string())
        .collect()
}

/// `echo "$VAR" | wc -l` — echo always emits one line.
fn echo_wc_l(var: &str) -> usize {
    if var.is_empty() {
        1
    } else {
        var.matches('\n').count() + 1
    }
}

/// awk `{if(arr[$NF] != 1){arr[$NF] = 1; print;}}` — dedup on last
/// whitespace-separated field, keeping first occurrences.
fn awk_dedup_last_field(lines: &[String]) -> Vec<String> {
    let mut seen = std::collections::HashSet::new();
    let mut out = Vec::new();
    for l in lines {
        let key = l.split_whitespace().last().unwrap_or("").to_string();
        if seen.insert(key) {
            out.push(l.clone());
        }
    }
    out
}

/// fnmatch-style glob for the case patterns used (`*`, `?`).
fn glob_match(pat: &str, s: &str) -> bool {
    let p: Vec<char> = pat.chars().collect();
    let t: Vec<char> = s.chars().collect();
    let (mut pi, mut ti) = (0usize, 0usize);
    let (mut star, mut mark) = (usize::MAX, 0usize);
    while ti < t.len() {
        if pi < p.len() && (p[pi] == '?' || p[pi] == t[ti]) {
            pi += 1;
            ti += 1;
        } else if pi < p.len() && p[pi] == '*' {
            star = pi;
            mark = ti;
            pi += 1;
        } else if star != usize::MAX {
            pi = star + 1;
            mark += 1;
            ti = mark;
        } else {
            return false;
        }
    }
    while pi < p.len() && p[pi] == '*' {
        pi += 1;
    }
    pi == p.len()
}

/// checksum_uniq: classify .changes Files/Checksums lines, optionally
/// filter by package type, then awk-dedup on the last field.
fn checksum_uniq(input: &str, remove_archdep: bool, remove_indep: bool) -> String {
    let lines = split_lines(input);
    let mut kept: Vec<String> = Vec::new();
    if !remove_archdep && !remove_indep {
        // Plain `awk` dedup — no classification at all.
        kept = lines;
    } else {
        for line in &lines {
            match classify_file_line(line) {
                Class::Empty | Class::Source => kept.push(line.clone()),
                Class::Indep => {
                    if !remove_indep {
                        kept.push(line.clone());
                    }
                }
                Class::Archdep => {
                    if !remove_archdep {
                        kept.push(line.clone());
                    }
                }
                Class::Unknown => {
                    let _ = writeln!(
                        io::stderr(),
                        "Unrecognised file, is it architecture-dependent?"
                    );
                    let _ = writeln!(io::stderr(), "{}", line);
                    break; // subshell exit: stop processing, keep partial
                }
            }
        }
    }
    let deduped = awk_dedup_last_field(&kept);
    let mut out = String::new();
    for l in deduped {
        out.push_str(&l);
        out.push('\n');
    }
    out
}

enum Class {
    Empty,
    Source,
    Indep,
    Archdep,
    Unknown,
}

/// case classification shared shape; `source_pat` selects between the
/// checksum_uniq and keep_binaries pattern sets.
fn classify_file_line(line: &str) -> Class {
    if line.is_empty() {
        return Class::Empty;
    }
    // checksum_uniq ordering:
    //   *.dsc|*.diff.gz|*.tar.*|*_source.buildinfo -> source
    //   *_all.deb|*_all.udeb|*_all.buildinfo       -> indep
    //   *.deb|*.udeb|*.buildinfo                  -> archdep
    if glob_match("*.dsc", line)
        || glob_match("*.diff.gz", line)
        || glob_match("*.tar.*", line)
        || glob_match("*_source.buildinfo", line)
    {
        Class::Source
    } else if glob_match("*_all.deb", line)
        || glob_match("*_all.udeb", line)
        || glob_match("*_all.buildinfo", line)
    {
        Class::Indep
    } else if glob_match("*.deb", line)
        || glob_match("*.udeb", line)
        || glob_match("*.buildinfo", line)
    {
        Class::Archdep
    } else {
        Class::Unknown
    }
}

/// keep_binaries classification (different pattern set — *.buildinfo is
/// grouped with source here). Returns the class and the package name
/// (`${file%%_*}` of the last token).
fn classify_keep_line(line: &str) -> (Class, String) {
    let file = line.rsplit(' ').next().unwrap_or("").to_string();
    let package = match file.find('_') {
        Some(i) => file[..i].to_string(),
        None => file.clone(),
    };
    if line.is_empty() {
        return (Class::Empty, package);
    }
    let cls = if glob_match("*.dsc", line)
        || glob_match("*.diff.gz", line)
        || glob_match("*.tar.*", line)
        || glob_match("*.buildinfo", line)
    {
        Class::Source
    } else if glob_match("*_all.deb", line) || glob_match("*_all.udeb", line) {
        Class::Indep
    } else if glob_match("*.deb", line) || glob_match("*.udeb", line) {
        Class::Archdep
    } else {
        Class::Unknown
    };
    (cls, package)
}

/// `grep PAT "$@"` style raw-line grep for error paths. With multiple
/// file operands grep prefixes each line with `filename:`.
fn grep_raw(pattern_pred: &dyn Fn(&str) -> bool, files: &[String]) -> String {
    let multi = files.len() > 1;
    let mut out = String::new();
    for f in files {
        if let Ok(text) = fs::read_to_string(f) {
            for line in text.lines() {
                if pattern_pred(line) {
                    if multi {
                        out.push_str(f);
                        out.push(':');
                    }
                    out.push_str(line);
                    out.push('\n');
                }
            }
        }
    }
    out
}

// ---------- main run ----------

pub fn run(args: &[String], prog: &str) -> i32 {
    let mut file_out = false;
    let mut delete = false;
    let mut remove_archdep = false;
    let mut remove_indep = false;

    let mut i = 0;
    while i < args.len() {
        let a = args[i].as_str();
        match a {
            "-h" | "--help" => {
                print!("{}", usage_text(prog));
                return 0;
            }
            "--version" => {
                print!("{}", version_text(prog));
                return 0;
            }
            "-f" => file_out = true,
            "-d" => delete = true,
            "-i" | "--indep" => remove_archdep = true,
            "-S" | "--source" => {
                remove_archdep = true;
                remove_indep = true;
            }
            s if s.starts_with('-') => {
                let _ = writeln!(
                    io::stderr(),
                    "Unrecognised option {s}.  Use {prog} --help for help"
                );
                return 1;
            }
            _ => break,
        }
        i += 1;
    }
    let files = args[i..].to_vec();

    if files.len() < 2 {
        let _ = writeln!(io::stderr(), "Not enough parameters.");
        let _ = writeln!(io::stderr(), "{}", USAGE.replacen("mergechanges", prog, 1));
        return 1;
    }

    // Sanity check #1: files must be readable (`test -r`).
    for f in &files {
        // `test -r $f` is unquoted in the reference — word-split.
        let readable = f
            .split_whitespace()
            .all(|w| fs::File::open(w).is_ok() || Path::new(w).is_dir());
        if !readable {
            let _ = writeln!(io::stderr(), "ERROR: Cannot read {f}!");
            return 1;
        }
    }

    // Architecture: merge + filters. A grep finding nothing kills the
    // script silently via set -e.
    let archs_raw = get_field("Architecture", &files);
    let archs_tr = tr_space_nl(&archs_raw);
    let mut archs = sort_u(&archs_tr);
    if remove_archdep {
        archs.retain(|l| l == "all" || l == "source");
        if archs.is_empty() {
            return 1; // grep exit 1 under set -e
        }
    }
    if remove_indep {
        archs.retain(|l| l != "all");
        if archs.is_empty() {
            return 1;
        }
    }
    // `tr '\n' ' ' | sed 's/ $//'`
    let archs_str = {
        let mut s = tr_nl_space(&archs.join("\n"));
        if s.ends_with(' ') {
            s.pop();
        }
        s
    };

    // Field merges.
    let version = sort_u(&get_field("Version", &files)).join("\n");
    let sversion = {
        // perl -pe 's/^\d+://' per line
        version
            .lines()
            .map(|l| {
                let digits: String = l.chars().take_while(|c| c.is_ascii_digit()).collect();
                if !digits.is_empty() && l[digits.len()..].starts_with(':') {
                    l[digits.len() + 1..].to_string()
                } else {
                    l.to_string()
                }
            })
            .collect::<Vec<_>>()
            .join("\n")
    };
    let source = sort_u(&get_field("Source", &files)).join("\n");
    let descriptions = sort_u(&get_field("Description", &files)).join("\n");
    let formats = sort_u(&get_field("Format", &files)).join("\n");
    // Command substitution strips trailing newlines: a "\n"-only
    // result becomes the empty string.
    let files_merged = checksum_uniq(&get_field("Files", &files), remove_archdep, remove_indep)
        .trim_end_matches('\n')
        .to_string();
    let sha1s = checksum_uniq(
        &get_field("Checksums-Sha1", &files),
        remove_archdep,
        remove_indep,
    )
    .trim_end_matches('\n')
    .to_string();
    let sha256s = checksum_uniq(
        &get_field("Checksums-Sha256", &files),
        remove_archdep,
        remove_indep,
    )
    .trim_end_matches('\n')
    .to_string();

    // CHECKSUMS field names: `grep -h "^Checksums-.*:" | sort -u`
    let checksum_names = sort_u(&{
        let mut s = String::new();
        for f in &files {
            if let Ok(text) = fs::read_to_string(f) {
                for line in text.lines() {
                    if line.starts_with("Checksums-") && line.contains(':') {
                        s.push_str(line);
                        s.push('\n');
                    }
                }
            }
        }
        s
    })
    .join("\n");
    let unsup: Vec<&str> = checksum_names
        .lines()
        .filter(|l| !(l.starts_with("Checksums-Sha1:") || l.starts_with("Checksums-Sha256:")))
        .collect();
    let unsupchecksums = unsup.join("\n");

    // Sanity check #2: versions must match.
    if echo_wc_l(&version) != 1 {
        let _ = writeln!(io::stderr(), "ERROR: Version numbers do not match:");
        let g = grep_raw(
            &|l| {
                l.starts_with("Version: ")
                    && l.as_bytes().get(9).is_some_and(|b| b.is_ascii_digit())
            },
            &files,
        );
        let _ = write!(io::stderr(), "{}", g);
        return 1;
    }
    // Sanity check #3: sources must match.
    if echo_wc_l(&source) != 1 {
        let _ = writeln!(io::stderr(), "Error: Source packages do not match:");
        let g = grep_raw(&|l| l.starts_with("Source: "), &files);
        let _ = write!(io::stderr(), "{}", g);
        return 1;
    }
    // Sanity check #4: descriptions for same binary must match.
    {
        let stripped: Vec<String> = descriptions
            .lines()
            .map(|l| {
                // sed 's/ \+- .*$//' — strip from first run of
                // whitespace followed by "- ".
                match find_dash_sep(l) {
                    Some(i) => l[..i].to_string(),
                    None => l.to_string(),
                }
            })
            .collect();
        let mut dup = false;
        for w in stripped.windows(2) {
            if w[0] == w[1] {
                dup = true;
            }
        }
        if dup {
            let _ = writeln!(io::stderr(), "Error: Descriptions do not match:");
            let _ = writeln!(io::stderr(), "{}", descriptions);
            return 1;
        }
    }
    // Sanity check #5: formats must match.
    let mut formats_final = formats.clone();
    let mut sha1s_final = sha1s.clone();
    let mut sha256s_final = sha256s.clone();
    let mut unsup_final = unsupchecksums.clone();
    if echo_wc_l(&formats) != 1 {
        if formats == "1.7\n1.8" {
            formats_final = "1.7".to_string();
            unsup_final = String::new();
            sha1s_final = String::new();
            sha256s_final = String::new();
        } else {
            let _ = writeln!(
                io::stderr(),
                "Error: Changes files have different Format fields:"
            );
            let g = grep_raw(&|l| l.starts_with("Format: "), &files);
            let _ = write!(io::stderr(), "{}", g);
            return 1;
        }
    }
    // Sanity check #6: known format.
    if formats_final != "1.7" && formats_final != "1.8" {
        let _ = writeln!(io::stderr(), "Error: Changes files use unknown Format:");
        let _ = writeln!(io::stderr(), "{}", formats_final);
        return 1;
    }
    // Sanity check #7: unsupported checksums.
    if !unsup_final.is_empty() {
        let _ = writeln!(io::stderr(), "Error: Unsupported checksum fields:");
        let _ = writeln!(io::stderr(), "{}", unsup_final);
        return 1;
    }

    // PGP strip decision: grep -q "BEGIN PGP SIGNED MESSAGE" "$1"
    let first = fs::read_to_string(&files[0]).unwrap_or_default();
    let signed = first.contains("BEGIN PGP SIGNED MESSAGE");
    // perl -ne 'next if 1../^$/; next if /^$/..1; print'
    // => keep lines strictly between the first and second blank lines;
    //    exactly one blank => keep everything after it; zero blanks =>
    //    empty output.
    let stripped_content = if signed {
        strip_pgp(&first)
    } else {
        first.clone()
    };

    // Binary: merge.
    let binary_raw = get_field("Binary", &files);
    let binary_lines = sort_u(&tr_space_nl(&binary_raw));
    let mut binary = binary_lines.clone();
    let mut descriptions_final = descriptions.clone();

    if remove_archdep && remove_indep {
        binary = Vec::new();
        descriptions_final = String::new();
    } else if remove_archdep || remove_indep {
        // keep_binaries from get_field Files (raw, unfiltered).
        let files_field = get_field("Files", &files);
        let mut keep_lines: Vec<String> = Vec::new();
        let binary_set: Vec<String> = binary_lines.clone();
        for line in split_lines(&files_field) {
            let (cls, pkg) = classify_keep_line(&line);
            match cls {
                Class::Empty => keep_lines.push(String::new()),
                Class::Source => {}
                Class::Indep | Class::Archdep => {
                    // `echo "$line" >&2` for the warning case uses the
                    // raw line.
                    let in_binary = binary_set.iter().any(|b| b == &pkg);
                    if !in_binary {
                        let _ = writeln!(io::stderr(), "Warning: {pkg} not found in Binary field");
                        let _ = writeln!(io::stderr(), "{}", line);
                    }
                    let is_indep = matches!(cls, Class::Indep);
                    if (is_indep && !remove_indep) || (!is_indep && !remove_archdep) {
                        keep_lines.push(pkg.to_string());
                    }
                }
                Class::Unknown => {
                    let _ = writeln!(
                        io::stderr(),
                        "Unrecognised file, is it architecture-dependent?"
                    );
                    let _ = writeln!(io::stderr(), "{}", line);
                    break; // subshell exit: stop processing
                }
            }
        }
        // keep_binaries = lines | tr '\n' ' '
        let keep_binaries = tr_nl_space(&keep_lines.join("\n"));
        // BINARY filter: keep lines where " $keep " contains " $line "
        let hay = format!(" {}", keep_binaries);
        binary = binary_lines
            .iter()
            .filter(|l| hay.contains(&format!(" {} ", l)))
            .cloned()
            .collect();
        // DESCRIPTIONS filter by first-word package.
        let dlines: Vec<String> = split_lines(&descriptions_final);
        descriptions_final = dlines
            .iter()
            .filter(|l| {
                let pkg = l.split(' ').next().unwrap_or("");
                hay.contains(&format!(" {} ", pkg))
            })
            .cloned()
            .collect::<Vec<_>>()
            .join("\n");
    }
    let binary_str = {
        let mut s = tr_nl_space(&binary.join("\n"));
        if s.ends_with(' ') {
            s.pop();
        }
        s
    };

    // DESCFILE: `printf "Description:"` then `echo "$DESCRIPTIONS" |
    // sed 's/^/ /'` — the " " prefix of the first (empty) line lands on
    // the same line as "Description:".
    let descfile_text = if !descriptions_final.is_empty() {
        let mut t = "Description:".to_string();
        for l in split_lines(&descriptions_final) {
            t.push(' ');
            t.push_str(&l);
            t.push('\n');
        }
        t
    } else {
        String::new()
    };
    let descfile: Vec<String> = split_lines(&descfile_text);

    // awk transformation over the stripped first file.
    let awk_out = awk_transform(
        &stripped_content,
        &archs_str,
        &binary_str,
        &formats_final,
        &descfile,
    );

    // Append Checksums-Sha1, Checksums-Sha256, Files.
    let mut result = awk_out;
    let append_block = |name: &str, val: &str, out: &mut String| {
        if !val.is_empty() {
            out.push_str(name);
            out.push(':');
            for l in split_lines(val) {
                out.push(' ');
                out.push_str(&l);
                out.push('\n');
            }
        }
    };
    // Wait — the reference uses `echo '${SHA1S}' | sed 's/^/ /'`:
    // SHA1S begins with "\n" (empty first line) producing a " " line.
    // split_lines drops the leading empty? split_lines("\nl1\n") gives
    // ["", "l1"] — the "" becomes " " line. Good.
    append_block("Checksums-Sha1", &sha1s_final, &mut result);
    append_block("Checksums-Sha256", &sha256s_final, &mut result);
    // Files: appended unconditionally — `echo '${FILES}'` on empty input
    // still yields one blank record, so the block always has a " " line.
    result.push_str("Files:");
    let flines = split_lines(&files_merged);
    if flines.is_empty() {
        result.push_str(" \n");
    } else {
        for l in flines {
            result.push(' ');
            result.push_str(&l);
            result.push('\n');
        }
    }

    if file_out {
        let dir = Path::new(&files[0])
            .parent()
            .map(|p| p.to_string_lossy().into_owned())
            .unwrap_or_else(|| ".".to_string());
        let dir = if dir.is_empty() { "." } else { dir.as_str() };
        let out_path = format!("{}/{}_{}_multi.changes", dir, source, sversion);
        if fs::write(&out_path, &result).is_err() {
            return 1;
        }
    } else {
        print!("{}", result);
        let _ = io::stdout().flush();
    }

    if delete {
        for f in &files {
            if let Err(e) = fs::remove_file(f) {
                let msg = e.to_string();
                let msg = msg.split(" (os error").next().unwrap_or(&msg);
                let _ = writeln!(io::stderr(), "rm: cannot remove '{f}': {msg}");
                return 1;
            }
        }
    }
    0
}

/// sed 's/ \+- .*$//' — find index of first whitespace-run followed by
/// "- ".
fn find_dash_sep(line: &str) -> Option<usize> {
    let b = line.as_bytes();
    let mut i = 0;
    while i < b.len() {
        if b[i] == b' ' {
            let mut j = i;
            while j < b.len() && b[j] == b' ' {
                j += 1;
            }
            if j + 1 < b.len() && b[j] == b'-' && b[j + 1] == b' ' {
                return Some(i);
            }
            i = j;
        } else {
            i += 1;
        }
    }
    None
}

/// perl flip-flop strip: keep lines between first and second blank.
fn strip_pgp(text: &str) -> String {
    let lines: Vec<&str> = text.lines().collect();
    let mut blank_idx: Vec<usize> = Vec::new();
    for (i, l) in lines.iter().enumerate() {
        if l.is_empty() {
            blank_idx.push(i);
        }
    }
    let kept: &[&str] = match blank_idx.len() {
        0 => &[],
        1 => &lines[blank_idx[0] + 1..],
        _ => &lines[blank_idx[0] + 1..blank_idx[1]],
    };
    let mut out = String::new();
    for l in kept {
        out.push_str(l);
        out.push('\n');
    }
    out
}

/// The big awk program from the reference script.
fn awk_transform(
    content: &str,
    archs: &str,
    binary_field: &str,
    formats: &str,
    descfile: &[String],
) -> String {
    let mut out = String::new();
    let mut deleting = false;
    for line in split_lines(content) {
        let starts_nonspace = !line.is_empty() && !line.starts_with(' ');
        if starts_nonspace {
            deleting = false;
        }
        if line.starts_with(' ') {
            if !deleting {
                out.push_str(&line);
                out.push('\n');
            }
            continue;
        }
        if let Some(rest) = line.strip_prefix("Architecture: ") {
            let _ = rest;
            out.push_str("Architecture: ");
            out.push_str(archs);
            out.push('\n');
            deleting = true;
            continue;
        }
        if line.starts_with("Source: ") {
            if !binary_field.is_empty() {
                out.push_str("Binary: ");
                out.push_str(binary_field);
                out.push('\n');
            }
            out.push_str(&line);
            out.push('\n');
            continue;
        }
        if line.starts_with("Binary: ") {
            deleting = true;
            continue;
        }
        if line.starts_with("Changes:") {
            for d in descfile {
                out.push_str(d);
                out.push('\n');
            }
            out.push_str(&line);
            out.push('\n');
            continue;
        }
        if line.starts_with("Format: ") {
            out.push_str("Format: ");
            out.push_str(formats);
            out.push('\n');
            deleting = true;
            continue;
        }
        if (line.starts_with("Checksums-") && line.contains(':'))
            || line.starts_with("Files:")
            || line.starts_with("Description:")
        {
            deleting = true;
            continue;
        }
        out.push_str(&line);
        out.push('\n');
    }
    out
}
