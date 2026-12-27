//! Narrow Python source-structure probe for the normal automatic inventory.
//! Three explicitly allowed small files are read through pinned ordinary
//! handles; only positive structural facts and byte witnesses leave this module.
use super::pinned::Dir;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::path::Path;

pub const REQUIREMENTS_LIMIT: usize = 16 * 1024;
pub const ENTRY_LIMIT: usize = 64 * 1024;
const HEAD_LIMIT: usize = 512;

fn package_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.')
}
fn package_name(s: &str) -> bool {
    s.chars().next().is_some_and(|c| c.is_ascii_alphanumeric()) && s.chars().all(package_char)
}
fn requirement_line(raw: &str) -> bool {
    let mut s = raw.trim();
    let end = s.find(|c: char| !package_char(c)).unwrap_or(s.len());
    if !package_name(&s[..end]) {
        return false;
    }
    s = s[end..].trim();
    if let Some(extras) = s.strip_prefix('[') {
        let Some(end) = extras.find(']') else {
            return false;
        };
        if !extras[..end]
            .split(',')
            .all(|name| package_name(name.trim()))
        {
            return false;
        }
        s = extras[end + 1..].trim();
    }
    if s.is_empty() {
        return true;
    }
    s.split(',').all(|spec| {
        let spec = spec.trim();
        let Some(op) = ["===", "==", "!=", ">=", "<=", "~=", ">", "<"]
            .iter()
            .find(|op| spec.starts_with(**op))
        else {
            return false;
        };
        let v = spec[op.len()..].trim();
        !v.is_empty()
            && v.chars().any(|c| c.is_ascii_digit())
            && v.chars().all(|c| {
                c.is_ascii_alphanumeric() || matches!(c, '.' | '*' | '+' | '_' | '-' | '!')
            })
    })
}
fn requirements_structure(text: &str) -> bool {
    let mut count = 0;
    for line in text.lines() {
        let line = line.split('#').next().unwrap_or("").trim();
        if line.is_empty() {
            continue;
        }
        if !requirement_line(line) {
            return false;
        }
        count += 1;
    }
    count > 0
}
fn valid_head(text: &str) -> bool {
    let text = text.trim_end_matches(['\r', '\n']);
    if let Some(branch) = text.strip_prefix("ref: refs/heads/") {
        return !branch.is_empty()
            && branch.split('/').all(|part| {
                !part.is_empty()
                    && part != "."
                    && part != ".."
                    && !part.ends_with('.')
                    && part
                        .chars()
                        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-'))
            });
    }
    matches!(text.len(), 40 | 64)
        && text.bytes().all(|c| c.is_ascii_hexdigit())
        && text.bytes().any(|c| c != b'0')
}

// A conservative lexical structural check, not a Python interpreter or AST.
// Mask comments and all quoted strings (including multiline strings) before
// checking an actual import statement and function definition with a suite.
// Incomplete/uncertain lexical forms do not provide positive evidence.
fn python_structure(text: &str) -> bool {
    if text.contains(['\0', '\u{1}']) {
        return false;
    }
    let input = text.as_bytes();
    let mut masked = input.to_vec();
    let mut i = 0;
    let mut quote: Option<(u8, usize)> = None;
    while i < input.len() {
        let c = input[i];
        if let Some((q, n)) = quote {
            if c == b'\\' {
                masked[i] = b' ';
                i += 1;
                if i < input.len() {
                    if input[i] != b'\n' {
                        masked[i] = b' ';
                    }
                    i += 1;
                }
                continue;
            }
            if c == q
                && input
                    .get(i..i + n)
                    .is_some_and(|a| a.iter().all(|b| *b == q))
            {
                masked[i..i + n].fill(b' ');
                i += n;
                quote = None;
                continue;
            }
            if c == b'\n' && n == 1 {
                return false;
            }
            if c != b'\n' {
                masked[i] = b' ';
            }
            i += 1;
        } else if c == b'#' {
            while i < input.len() && input[i] != b'\n' {
                masked[i] = b' ';
                i += 1;
            }
        } else if c == b'\'' || c == b'"' {
            let n = if input
                .get(i..i + 3)
                .is_some_and(|a| a.iter().all(|b| *b == c))
            {
                3
            } else {
                1
            };
            masked[i..i + n].fill(b' ');
            // Represent a string token, never the string's contents. Interior
            // and closing delimiters stay masked, including multiline text.
            masked[i] = 1;
            i += n;
            quote = Some((c, n));
        } else {
            i += 1;
        }
    }
    if quote.is_some() {
        return false;
    }
    let Ok(masked) = String::from_utf8(masked) else {
        return false;
    };
    let lines: Vec<_> = masked.lines().collect();
    fn identifier(s: &str) -> bool {
        s.chars()
            .next()
            .is_some_and(|c| c.is_ascii_alphabetic() || c == '_')
            && s.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
            && !matches!(
                s,
                "import"
                    | "from"
                    | "def"
                    | "async"
                    | "as"
                    | "if"
                    | "else"
                    | "for"
                    | "while"
                    | "return"
                    | "pass"
                    | "not"
                    | "and"
                    | "or"
                    | "in"
                    | "is"
                    | "raise"
                    | "yield"
                    | "class"
                    | "try"
                    | "except"
                    | "with"
                    | "lambda"
                    | "None"
                    | "True"
                    | "False"
                    | "assert"
                    | "await"
                    | "break"
                    | "continue"
                    | "del"
                    | "elif"
                    | "finally"
                    | "global"
                    | "nonlocal"
            )
    }
    fn dotted(s: &str) -> bool {
        !s.is_empty() && s.split('.').all(identifier)
    }
    fn alias_name(s: &str, allow_dots: bool) -> bool {
        let words: Vec<_> = s.split_whitespace().collect();
        let valid = |n: &str| if allow_dots { dotted(n) } else { identifier(n) };
        match words.as_slice() {
            [name] => valid(name),
            [name, "as", alias] => valid(name) && identifier(alias),
            _ => false,
        }
    }
    fn imports(line: &str) -> bool {
        let l = line.trim();
        if let Some(rest) = l.strip_prefix("import ") {
            return rest.split(',').all(|n| alias_name(n, true));
        }
        if let Some(rest) = l.strip_prefix("from ") {
            let Some((module, names)) = rest.split_once(" import ") else {
                return false;
            };
            let rest = module.trim_start_matches('.');
            if !(dotted(rest) || (!module.is_empty() && rest.is_empty())) {
                return false;
            }
            if names.trim() == "*" {
                return true;
            }
            let names = names.trim();
            let names = if let Some(n) = names.strip_prefix('(').and_then(|n| n.strip_suffix(')')) {
                n.trim_end().strip_suffix(',').unwrap_or(n)
            } else {
                names
            };
            return names.split(',').all(|n| alias_name(n, false));
        }
        false
    }
    fn annotation(s: &str) -> bool {
        // Deliberately accept only simple name/union annotations. Complex
        // signatures need another verified construct, not a guessed parse.
        !s.trim().is_empty() && s.split('|').all(|t| dotted(t.trim()) || t.trim() == "None")
    }
    fn string_token(s: &str) -> bool {
        let Some(prefix) = s.strip_suffix('\u{1}') else {
            return false;
        };
        matches!(
            prefix.to_ascii_lowercase().as_str(),
            "" | "r" | "u" | "f" | "b" | "fr" | "rf" | "br" | "rb"
        )
    }
    fn simple_expr(s: &str, depth: u8) -> bool {
        let s = s.trim();
        if s.is_empty() || depth > 3 {
            return false;
        }
        if string_token(s)
            || matches!(s, "None" | "True" | "False")
            || dotted(s)
            || (s.chars().any(|c| c.is_ascii_digit()) && s.parse::<f64>().is_ok())
        {
            return true;
        }
        // A limited call shape, not a Python parser or evaluator. Each
        // comma-separated argument must be independently recognizable.
        let Some((name, args)) = s.split_once('(') else {
            return false;
        };
        let Some(args) = args.strip_suffix(')') else {
            return false;
        };
        if !dotted(name.trim()) {
            return false;
        }
        if args.trim().is_empty() {
            return true;
        }
        let args = args.trim_end().strip_suffix(',').unwrap_or(args);
        args.split(',').all(|arg| {
            if let Some((name, value)) = arg.split_once('=') {
                identifier(name.trim()) && simple_expr(value, depth + 1)
            } else {
                simple_expr(arg, depth + 1)
            }
        })
    }
    fn parameters(raw: &str) -> bool {
        let raw = raw.trim();
        if raw.is_empty() {
            return true;
        }
        let raw = raw.strip_suffix(',').unwrap_or(raw);
        let mut seen = std::collections::BTreeSet::new();
        raw.split(',').all(|p| {
            let p = p.trim();
            if let Some((decl, value)) = p.split_once('=') {
                if !simple_expr(value, 0) {
                    return false;
                }
                let name = if let Some((name, ty)) = decl.split_once(':') {
                    if !annotation(ty) {
                        return false;
                    }
                    name.trim()
                } else {
                    decl.trim()
                };
                identifier(name) && seen.insert(name)
            } else {
                let bare = p
                    .strip_prefix("**")
                    .or_else(|| p.strip_prefix('*'))
                    .unwrap_or(p);
                let name = if let Some((n, ty)) = bare.split_once(':') {
                    if !annotation(ty) {
                        return false;
                    }
                    n.trim()
                } else {
                    bare.trim()
                };
                identifier(name) && seen.insert(name)
            }
        })
    }
    fn recognizable_suite(s: &str) -> bool {
        let s = s.trim();
        if s == "pass" || s == "return" {
            return true;
        }
        for keyword in ["return ", "raise ", "yield "] {
            if let Some(expr) = s.strip_prefix(keyword) {
                return simple_expr(expr, 0);
            }
        }
        if let Some((name, value)) = s.split_once('=') {
            if dotted(name.trim()) && simple_expr(value, 0) {
                return true;
            }
        }
        // Only a full recognizable call, not arbitrary words/identifiers.
        s.contains('(') && simple_expr(s, 0)
    }
    if !lines.iter().any(|line| imports(line)) {
        return false;
    }
    lines.iter().enumerate().any(|(index, line)| {
        let l = line.trim();
        let Some(rest) = l
            .strip_prefix("def ")
            .or_else(|| l.strip_prefix("async def "))
        else {
            return false;
        };
        let Some((name, args)) = rest.split_once('(') else {
            return false;
        };
        let Some((params, after)) = args.split_once(')') else {
            return false;
        };
        let Some((ret, body)) = after.split_once(':') else {
            return false;
        };
        let ret = ret.trim();
        if !identifier(name.trim())
            || !parameters(params)
            || !(ret.is_empty() || ret.strip_prefix("->").is_some_and(annotation))
        {
            return false;
        }
        if !body.trim().is_empty() {
            return recognizable_suite(body);
        }
        let indent = line.len() - line.trim_start().len();
        lines[index + 1..]
            .iter()
            .find(|l| !l.trim().is_empty() && !string_token(l.trim()))
            .is_some_and(|next| {
                next.len() - next.trim_start().len() > indent && recognizable_suite(next)
            })
    })
}

fn on_volume(dir: &Dir, root_id: &Value, instance: &str) -> bool {
    dir.identity()
        .is_some_and(|v| v["volume_id"] == root_id["volume_id"])
        && dir
            .volume_instance()
            .is_some_and(|s| s.eq_ignore_ascii_case(instance))
}
fn token(s: &str) -> bool {
    !s.is_empty() && s != "." && s != ".." && !s.contains(['\\', '/', ':', '\0'])
}
fn head_witness(dir: &Dir, root_id: &Value) -> Option<(Vec<u8>, Value, Value)> {
    // Ordinary direct leaf, exactly .git/HEAD: never follow a gitdir: path
    // or a symbolic branch reference into additional repository files.
    witnessed(dir, "HEAD", None, HEAD_LIMIT, root_id)
}
fn witnessed(
    dir: &Dir,
    name: &str,
    expected_size: Option<u64>,
    limit: usize,
    root_id: &Value,
) -> Option<(Vec<u8>, Value, Value)> {
    let stamp = dir.regular_stamp(name).ok()?;
    let size = stamp["size"]
        .as_u64()
        .filter(|s| *s > 0 && *s <= limit as u64)?;
    if stamp["identity"]["volume_id"] != root_id["volume_id"]
        || expected_size.is_some_and(|s| s != size)
    {
        return None;
    }
    let (bytes, actual, links) = dir.read_witnessed_unique(name, &stamp, limit).ok()?;
    if actual != stamp || links != 1 {
        return None;
    }
    let receipt = json!({"identity":stamp["identity"],"size":size,"sha256":format!("{:x}",Sha256::digest(&bytes))});
    Some((bytes, receipt, stamp))
}

/// Only accepts a directory already observed in the shallow root. Recheck
/// root identity and the volume instance, bind each ordinary component, match
/// the observed sizes, verify direct file handles before and after reading.
pub fn verify(
    root: &Path,
    root_id: &Value,
    expected_instance: Option<&str>,
    relative: &str,
    requirements_size: u64,
    entry: &str,
    entry_size: u64,
    readme_size: u64,
) -> Option<Value> {
    if !matches!(entry, "main.py" | "app.py" | "server.py" | "web.py")
        || relative == "."
        || readme_size == 0
        || requirements_size == 0
        || requirements_size > REQUIREMENTS_LIMIT as u64
        || entry_size == 0
        || entry_size > ENTRY_LIMIT as u64
    {
        return None;
    }
    let pieces: Vec<_> = relative.split('/').collect();
    if pieces.len() > 3 || pieces.is_empty() || !pieces.iter().all(|p| token(p)) {
        return None;
    }
    let chain = Dir::chain(root).ok()?;
    let base = chain.last()?;
    if base.identity().as_ref() != Some(root_id) || !base.simulation_local() {
        return None;
    }
    let instance = base.volume_instance()?;
    if expected_instance.is_some_and(|s| !instance.eq_ignore_ascii_case(s)) {
        return None;
    }
    let mut dirs = Vec::new();
    for piece in pieces {
        let d = dirs.last().unwrap_or(base).child(piece).ok()?;
        if !on_volume(&d, root_id, &instance) {
            return None;
        }
        dirs.push(d);
    }
    let dir = dirs.last()?;
    let parent_stamp = dir.stable_stamp().ok()?;
    let git = dir.child(".git").ok()?;
    if !on_volume(&git, root_id, &instance) {
        return None;
    }
    let git_stamp = git.stable_stamp().ok()?;
    // README is supporting ordinary-file metadata only, never opened for text.
    let readme = dir.regular_stamp("README.md").ok()?;
    if readme["size"].as_u64() != Some(readme_size)
        || readme["identity"]["volume_id"] != root_id["volume_id"]
        || dir.resource_stamp("README.md").ok()?["link_count"].as_u64() != Some(1)
    {
        return None;
    }
    let (head, head_receipt, head_stamp) = head_witness(&git, root_id)?;
    if !valid_head(std::str::from_utf8(&head).ok()?) {
        return None;
    }
    let (req, req_receipt, req_stamp) = witnessed(
        dir,
        "requirements.txt",
        Some(requirements_size),
        REQUIREMENTS_LIMIT,
        root_id,
    )?;
    if !requirements_structure(std::str::from_utf8(&req).ok()?) {
        return None;
    }
    let (source, source_receipt, source_stamp) =
        witnessed(dir, entry, Some(entry_size), ENTRY_LIMIT, root_id)?;
    if !python_structure(std::str::from_utf8(&source).ok()?) {
        return None;
    }
    if dir.stable_stamp().ok()? != parent_stamp
        || git.stable_stamp().ok()? != git_stamp
        || dir.regular_stamp("README.md").ok()? != readme
        || git.regular_stamp("HEAD").ok()? != head_stamp
        || dir.regular_stamp("requirements.txt").ok()? != req_stamp
        || dir.regular_stamp(entry).ok()? != source_stamp
        || base.identity().as_ref() != Some(root_id)
        || !on_volume(base, root_id, &instance)
        || !on_volume(dir, root_id, &instance)
        || !on_volume(&git, root_id, &instance)
    {
        return None;
    }
    Some(json!({
        "directory_identity":dir.identity()?,
        "git_directory_identity":git.identity()?,
        "git_head":{"path":".git/HEAD","witness":head_receipt,"structure":"head_reference_or_detached"},
        "requirements":{"path":"requirements.txt","witness":req_receipt,"structure":"direct_dependency_lines"},
        "source_entry":{"path":entry,"witness":source_receipt,"structure":"import_and_function_definition"},
        "readme":{"path":"README.md","identity":readme["identity"],"size":readme_size},
        "source_text_retained":false,"execution_verified":false,"git_repository_fully_verified":false
    }))
}

#[cfg(test)]
mod tests;
