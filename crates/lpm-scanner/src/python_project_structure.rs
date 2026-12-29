//! Narrow Python source-structure probe for the normal automatic inventory.
//! Up to three explicitly allowed small files are read through pinned ordinary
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

// Only actual Python syntax nodes are evidence. No source text, syntax tree,
// error position, or token content is exported. This is not CPython semantic
// validation, execution, or proof of the module's actual entrypoint.
const SOURCE_PARSE_BUDGET: std::time::Duration = std::time::Duration::from_millis(100);
const SOURCE_NODE_BUDGET: usize = 32_768;
const SOURCE_PARSE_METHOD: &str = "tree_sitter_python_0_25_0";

fn source_tree_structure(text: &str) -> Result<(), RejectDetail> {
    use RejectDetail::*;
    if text.is_empty() || text.len() > ENTRY_LIMIT || text.contains('\0') {
        return Err(ShapeNotRecognized);
    }
    let start = std::time::Instant::now();
    let mut parser = tree_sitter::Parser::new();
    parser
        .set_language(&tree_sitter_python::LANGUAGE.into())
        .map_err(|_| ParserUnavailable)?;
    let mut progress = |_: &tree_sitter::ParseState| start.elapsed() >= SOURCE_PARSE_BUDGET;
    let mut input =
        |offset: usize, _: tree_sitter::Point| text.as_bytes().get(offset..).unwrap_or_default();
    let options = tree_sitter::ParseOptions::new().progress_callback(&mut progress);
    let tree = parser
        .parse_with_options(&mut input, None, Some(options))
        .ok_or(ParseBudget)?;
    if start.elapsed() >= SOURCE_PARSE_BUDGET {
        return Err(ParseBudget);
    }
    let root = tree.root_node();
    let bytes = text.as_bytes();
    // A parser may leave whitespace outside the module range, but no actual
    // unseen input is accepted. Missing/error recovery is not positive proof.
    if root.kind() != "module"
        || root.has_error()
        || root.is_missing()
        || !bytes
            .get(..root.start_byte())
            .is_some_and(|x| x.iter().all(u8::is_ascii_whitespace))
        || !bytes
            .get(root.end_byte()..)
            .is_some_and(|x| x.iter().all(u8::is_ascii_whitespace))
    {
        return Err(ShapeNotRecognized);
    }
    if root.descendant_count() > SOURCE_NODE_BUDGET {
        return Err(ParseBudget);
    }
    let mut cursor = root.walk();
    let mut visited = 0usize;
    let mut has_import = false;
    let mut has_function = false;
    // Iterative depth-first cursor, even for deeply nested user input. Never
    // build a recursive AST or expose node text. Inspect the entire tree.
    loop {
        visited += 1;
        if visited > SOURCE_NODE_BUDGET || start.elapsed() >= SOURCE_PARSE_BUDGET {
            return Err(ParseBudget);
        }
        let node = cursor.node();
        if node.is_missing() || node.is_error() {
            return Err(ShapeNotRecognized);
        }
        match node.kind() {
            "import_statement" | "import_from_statement" | "future_import_statement" => {
                has_import = true
            }
            "function_definition" => {
                if let Some(body) = node.child_by_field_name("body") {
                    let mut body_cursor = body.walk();
                    if body
                        .named_children(&mut body_cursor)
                        .any(|n| n.kind() != "comment" && !n.is_missing())
                    {
                        has_function = true;
                    }
                }
            }
            _ => {}
        }
        if cursor.goto_first_child() {
            continue;
        }
        loop {
            if cursor.goto_next_sibling() {
                break;
            }
            if !cursor.goto_parent() {
                return if has_import && has_function {
                    Ok(())
                } else {
                    Err(ShapeNotRecognized)
                };
            }
        }
    }
}

// Retain the original source-local regression test entry without retaining
// an alternative, weaker acceptance path in the production probe.
#[cfg(test)]
fn python_structure(text: &str) -> bool {
    source_tree_structure(text).is_ok()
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
/// A fixed diagnostic vocabulary: never return the OS error string, path,
/// source text, dependency token or content excerpt. The decision is still
/// fail-closed; the detail records only the first failed stage.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum RejectStage {
    Input,
    RootChain,
    RootIdentity,
    RootLocality,
    RootVolume,
    Component,
    DirectoryStamp,
    GitDirectory,
    GitStamp,
    ReadmeMetadata,
    HeadMetadata,
    HeadHandle,
    HeadShape,
    ManifestMetadata,
    ManifestHandle,
    ManifestShape,
    RequirementsMetadata,
    RequirementsHandle,
    RequirementsShape,
    SourceMetadata,
    SourceHandle,
    SourceShape,
    FinalStamp,
    FinalRoot,
}
impl RejectStage {
    fn code(self) -> &'static str {
        use RejectStage::*;
        match self {
            Input => "input",
            RootChain => "root_chain",
            RootIdentity => "root_identity",
            RootLocality => "root_locality",
            RootVolume => "root_volume",
            Component => "component",
            DirectoryStamp => "directory_stamp",
            GitDirectory => "git_directory",
            GitStamp => "git_stamp",
            ReadmeMetadata => "readme_metadata",
            HeadMetadata => "head_metadata",
            HeadHandle => "head_handle",
            HeadShape => "head_shape",
            ManifestMetadata => "manifest_metadata",
            ManifestHandle => "manifest_handle",
            ManifestShape => "manifest_shape",
            RequirementsMetadata => "requirements_metadata",
            RequirementsHandle => "requirements_handle",
            RequirementsShape => "requirements_shape",
            SourceMetadata => "source_metadata",
            SourceHandle => "source_handle",
            SourceShape => "source_shape",
            FinalStamp => "final_stamp",
            FinalRoot => "final_root",
        }
    }
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum RejectDetail {
    UnsupportedInput,
    PermissionDenied,
    Missing,
    UnsafeOrChanged,
    Io,
    IdentityMismatch,
    VolumeMismatch,
    NonLocal,
    SizeLimit,
    ObservedSizeMismatch,
    LinkCount,
    InvalidUtf8,
    ShapeNotRecognized,
    ParserUnavailable,
    ParseBudget,
    StampChanged,
}
impl RejectDetail {
    fn code(self) -> &'static str {
        use RejectDetail::*;
        match self {
            UnsupportedInput => "unsupported_input",
            PermissionDenied => "permission_denied",
            Missing => "missing",
            UnsafeOrChanged => "unsafe_or_changed",
            Io => "io",
            IdentityMismatch => "identity_mismatch",
            VolumeMismatch => "volume_mismatch",
            NonLocal => "non_local",
            SizeLimit => "size_limit",
            ObservedSizeMismatch => "observed_size_mismatch",
            LinkCount => "link_count",
            InvalidUtf8 => "invalid_utf8",
            ShapeNotRecognized => "shape_not_recognized",
            ParserUnavailable => "parser_unavailable",
            ParseBudget => "parse_budget",
            StampChanged => "stamp_changed",
        }
    }
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ProbeRejection {
    pub stage: RejectStage,
    pub detail: RejectDetail,
}
impl ProbeRejection {
    fn new(stage: RejectStage, detail: RejectDetail) -> Self {
        Self { stage, detail }
    }
    fn io(stage: RejectStage, e: std::io::Error) -> Self {
        use std::io::ErrorKind::*;
        let detail = match e.kind() {
            PermissionDenied => RejectDetail::PermissionDenied,
            NotFound => RejectDetail::Missing,
            InvalidData | InvalidInput => RejectDetail::UnsafeOrChanged,
            _ => RejectDetail::Io,
        };
        Self::new(stage, detail)
    }
    pub fn as_json(self) -> Value {
        json!({"stage":self.stage.code(),"detail":self.detail.code()})
    }
}
type ProbeResult<T> = Result<T, ProbeRejection>;

fn witnessed(
    dir: &Dir,
    name: &str,
    expected_size: Option<u64>,
    limit: usize,
    root_id: &Value,
    metadata: RejectStage,
    handle: RejectStage,
) -> ProbeResult<(Vec<u8>, Value, Value)> {
    let stamp = dir
        .regular_stamp(name)
        .map_err(|e| ProbeRejection::io(metadata, e))?;
    let size = stamp["size"]
        .as_u64()
        .filter(|s| *s > 0 && *s <= limit as u64)
        .ok_or_else(|| ProbeRejection::new(metadata, RejectDetail::SizeLimit))?;
    if stamp["identity"]["volume_id"] != root_id["volume_id"] {
        return Err(ProbeRejection::new(metadata, RejectDetail::VolumeMismatch));
    }
    if expected_size.is_some_and(|s| s != size) {
        return Err(ProbeRejection::new(
            metadata,
            RejectDetail::ObservedSizeMismatch,
        ));
    }
    let (bytes, actual, links) = dir
        .read_witnessed_unique(name, &stamp, limit)
        .map_err(|e| ProbeRejection::io(handle, e))?;
    if actual != stamp {
        return Err(ProbeRejection::new(handle, RejectDetail::StampChanged));
    }
    if links != 1 {
        return Err(ProbeRejection::new(handle, RejectDetail::LinkCount));
    }
    let receipt = json!({"identity":stamp["identity"],"size":size,"sha256":format!("{:x}",Sha256::digest(&bytes))});
    Ok((bytes, receipt, stamp))
}

/// Retains the original fail-closed Option API without changing its callers.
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
    verify_diagnosed(
        root,
        root_id,
        expected_instance,
        relative,
        requirements_size,
        entry,
        entry_size,
        readme_size,
    )
    .ok()
}

/// Same bounded observation as verify; only the fixed failure vocabulary is new.
pub fn verify_diagnosed(
    root: &Path,
    root_id: &Value,
    expected_instance: Option<&str>,
    relative: &str,
    requirements_size: u64,
    entry: &str,
    entry_size: u64,
    readme_size: u64,
) -> ProbeResult<Value> {
    verify_project(
        root,
        root_id,
        expected_instance,
        relative,
        Evidence::Requirements {
            requirements_size,
            entry,
            entry_size,
            readme_size,
        },
    )
}

pub enum Evidence<'a> {
    Requirements {
        requirements_size: u64,
        entry: &'a str,
        entry_size: u64,
        readme_size: u64,
    },
    Pyproject {
        size: u64,
        parse: fn(&[u8]) -> Option<String>,
    },
}

pub fn verify_project(
    root: &Path,
    root_id: &Value,
    expected_instance: Option<&str>,
    relative: &str,
    evidence: Evidence<'_>,
) -> ProbeResult<Value> {
    use RejectDetail::*;
    use RejectStage::*;
    let reject = ProbeRejection::new;
    if relative == "." {
        return Err(reject(Input, UnsupportedInput));
    }
    if let Evidence::Requirements {
        requirements_size,
        entry,
        entry_size,
        readme_size,
    } = evidence
    {
        if !matches!(entry, "main.py" | "app.py" | "server.py" | "web.py") {
            return Err(reject(Input, UnsupportedInput));
        }
        if readme_size == 0
            || requirements_size == 0
            || requirements_size > REQUIREMENTS_LIMIT as u64
            || entry_size == 0
            || entry_size > ENTRY_LIMIT as u64
        {
            return Err(reject(Input, SizeLimit));
        }
    }
    let pieces: Vec<_> = relative.split('/').collect();
    if pieces.len() > 3 || pieces.is_empty() || !pieces.iter().all(|p| token(p)) {
        return Err(reject(Input, UnsupportedInput));
    }
    let chain = Dir::chain(root).map_err(|e| ProbeRejection::io(RootChain, e))?;
    let base = chain
        .last()
        .ok_or_else(|| reject(RootChain, UnsafeOrChanged))?;
    if base.identity().as_ref() != Some(root_id) {
        return Err(reject(RootIdentity, IdentityMismatch));
    }
    if !base.simulation_local() {
        return Err(reject(RootLocality, NonLocal));
    }
    let instance = base
        .volume_instance()
        .ok_or_else(|| reject(RootVolume, VolumeMismatch))?;
    if expected_instance.is_some_and(|s| !instance.eq_ignore_ascii_case(s)) {
        return Err(reject(RootVolume, VolumeMismatch));
    }
    let mut dirs = Vec::new();
    for piece in pieces {
        let d = dirs
            .last()
            .unwrap_or(base)
            .child(piece)
            .map_err(|e| ProbeRejection::io(Component, e))?;
        if !on_volume(&d, root_id, &instance) {
            return Err(reject(Component, VolumeMismatch));
        }
        dirs.push(d);
    }
    let dir = dirs
        .last()
        .ok_or_else(|| reject(Component, UnsafeOrChanged))?;
    let parent_stamp = dir
        .stable_stamp()
        .map_err(|e| ProbeRejection::io(DirectoryStamp, e))?;
    let git = dir
        .child(".git")
        .map_err(|e| ProbeRejection::io(GitDirectory, e))?;
    if !on_volume(&git, root_id, &instance) {
        return Err(reject(GitDirectory, VolumeMismatch));
    }
    let git_stamp = git
        .stable_stamp()
        .map_err(|e| ProbeRejection::io(GitStamp, e))?;
    // README is supporting ordinary-file metadata only, never opened for text.
    let readme = dir
        .regular_stamp("README.md")
        .map_err(|e| ProbeRejection::io(ReadmeMetadata, e))?;
    // Shallow reports only retain the README marker for requirements combinations.
    // For a pyproject, check direct metadata here without changing name-only reports.
    let readme_size = readme["size"]
        .as_u64()
        .filter(|n| *n > 0)
        .ok_or_else(|| reject(ReadmeMetadata, SizeLimit))?;
    if matches!(evidence, Evidence::Requirements { readme_size: expected, .. } if expected != readme_size)
    {
        return Err(reject(ReadmeMetadata, ObservedSizeMismatch));
    }
    if readme["identity"]["volume_id"] != root_id["volume_id"] {
        return Err(reject(ReadmeMetadata, VolumeMismatch));
    }
    if dir
        .resource_stamp("README.md")
        .map_err(|e| ProbeRejection::io(ReadmeMetadata, e))?["link_count"]
        .as_u64()
        != Some(1)
    {
        return Err(reject(ReadmeMetadata, LinkCount));
    }
    // Ordinary direct leaf, exactly .git/HEAD: never follow a gitdir path or ref.
    let (head, head_receipt, head_stamp) = witnessed(
        &git,
        "HEAD",
        None,
        HEAD_LIMIT,
        root_id,
        HeadMetadata,
        HeadHandle,
    )?;
    if !valid_head(std::str::from_utf8(&head).map_err(|_| reject(HeadShape, InvalidUtf8))?) {
        return Err(reject(HeadShape, ShapeNotRecognized));
    }
    let final_io = |e| ProbeRejection::io(FinalStamp, e);
    let mut proof = json!({
        "directory_identity":dir.identity().ok_or_else(||reject(FinalRoot,IdentityMismatch))?,
        "git_directory_identity":git.identity().ok_or_else(||reject(FinalRoot,IdentityMismatch))?,
        "git_head":{"path":".git/HEAD","witness":head_receipt,"structure":"head_reference_or_detached"},
        "readme":{"path":"README.md","identity":readme["identity"],"size":readme_size},
        "source_text_retained":false,"execution_verified":false,"git_repository_fully_verified":false
    });
    match evidence {
        Evidence::Pyproject { size, parse } => {
            let (bytes, receipt, stamp) = witnessed(
                dir,
                "pyproject.toml",
                Some(size),
                REQUIREMENTS_LIMIT,
                root_id,
                ManifestMetadata,
                ManifestHandle,
            )?;
            let name = parse(&bytes).ok_or_else(|| reject(ManifestShape, ShapeNotRecognized))?;
            if dir.regular_stamp("pyproject.toml").map_err(final_io)? != stamp {
                return Err(reject(FinalStamp, StampChanged));
            }
            proof["manifest"] = json!({"path":"pyproject.toml","witness":receipt,
                "structure":"pep621_project","package_name":name});
        }
        Evidence::Requirements {
            requirements_size,
            entry,
            entry_size,
            ..
        } => {
            let (req, req_receipt, req_stamp) = witnessed(
                dir,
                "requirements.txt",
                Some(requirements_size),
                REQUIREMENTS_LIMIT,
                root_id,
                RequirementsMetadata,
                RequirementsHandle,
            )?;
            if !requirements_structure(
                std::str::from_utf8(&req).map_err(|_| reject(RequirementsShape, InvalidUtf8))?,
            ) {
                return Err(reject(RequirementsShape, ShapeNotRecognized));
            }
            let (source, source_receipt, source_stamp) = witnessed(
                dir,
                entry,
                Some(entry_size),
                ENTRY_LIMIT,
                root_id,
                SourceMetadata,
                SourceHandle,
            )?;
            source_tree_structure(
                std::str::from_utf8(&source).map_err(|_| reject(SourceShape, InvalidUtf8))?,
            )
            .map_err(|detail| reject(SourceShape, detail))?;
            if dir.regular_stamp("requirements.txt").map_err(final_io)? != req_stamp
                || dir.regular_stamp(entry).map_err(final_io)? != source_stamp
            {
                return Err(reject(FinalStamp, StampChanged));
            }
            proof["requirements"] = json!({"path":"requirements.txt","witness":req_receipt,"structure":"direct_dependency_lines"});
            proof["source_entry"] = json!({"path":entry,"witness":source_receipt,"structure":"import_and_function_definition","parser_method":SOURCE_PARSE_METHOD});
        }
    }
    if dir.stable_stamp().map_err(final_io)? != parent_stamp
        || git.stable_stamp().map_err(final_io)? != git_stamp
        || dir.regular_stamp("README.md").map_err(final_io)? != readme
        || git.regular_stamp("HEAD").map_err(final_io)? != head_stamp
    {
        return Err(reject(FinalStamp, StampChanged));
    }
    if base.identity().as_ref() != Some(root_id) {
        return Err(reject(FinalRoot, IdentityMismatch));
    }
    if !on_volume(base, root_id, &instance)
        || !on_volume(dir, root_id, &instance)
        || !on_volume(&git, root_id, &instance)
    {
        return Err(reject(FinalRoot, VolumeMismatch));
    }
    Ok(proof)
}

#[cfg(test)]
mod diagnostic_tests;
#[cfg(test)]
mod syntax_tree_tests;
#[cfg(test)]
mod tests;
