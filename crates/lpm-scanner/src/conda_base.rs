//! Corroborate an observed top-level Conda distribution without enumerating
//! environments or package caches. Only the three PE headers are read.
use crate::{
    pinned::{stable_stamp, Dir},
    shallow_independent_entry::pe,
};
use serde_json::{json, Value};
use std::path::Path;

pub const FILES: [&str; 5] = [
    "_conda.exe",
    "python.exe",
    "Scripts/conda.exe",
    "condabin/conda.bat",
    "conda-meta/history",
];

pub fn verify(
    root: &Path,
    identity: &Value,
    instance: &str,
    base: &str,
    proof: &Value,
    sizes: &[u64; 5],
) -> Option<Value> {
    if !crate::relative(base) || base == "." || base.contains('/') {
        return None;
    }
    let chain = Dir::chain(root).ok()?;
    let anchor = chain.last()?;
    let local = |d: &Dir| {
        d.identity()
            .is_some_and(|v| v["volume_id"] == identity["volume_id"])
            && d.volume_instance()
                .is_some_and(|v| v.eq_ignore_ascii_case(instance))
    };
    if anchor.identity().as_ref() != Some(identity) || !local(anchor) {
        return None;
    }
    let dir = anchor.child(base).ok()?;
    let matches_base =
        |d: &Dir| local(d) && d.stable_stamp().ok().as_ref() == Some(&proof["directory_stamp"]);
    if !matches_base(&dir) {
        return None;
    }
    let mut files = Vec::new();
    let mut ids = std::collections::BTreeSet::new();
    for (path, &size) in FILES.into_iter().zip(sizes) {
        let child;
        let (parent, leaf) = if let Some((part, name)) = path.split_once('/') {
            child = dir.child(part).ok()?;
            if !local(&child) {
                return None;
            }
            (&child, name)
        } else {
            (&dir, path)
        };
        let stamp = parent.regular_stamp(leaf).ok()?;
        if size == 0
            || stamp["size"] != size
            || stamp["identity"]["volume_id"] != identity["volume_id"]
            || !ids.insert(stamp["identity"]["file_id"].as_str()?.to_owned())
        {
            return None;
        }
        let mut receipt =
            json!({"relative_path":path,"identity":stamp["identity"],"size_bytes":size});
        if leaf.ends_with(".exe") {
            let mut f = parent.regular(leaf).ok()?;
            if stable_stamp(&f, false).ok()? != stamp {
                return None;
            }
            receipt["pe"] = pe(&mut f, size)?;
            if stable_stamp(&f, false).ok()? != stamp {
                return None;
            }
        }
        if parent.regular_stamp(leaf).ok()? != stamp {
            return None;
        }
        files.push(receipt);
    }
    if !matches_base(&anchor.child(base).ok()?)
        || Dir::chain(root).ok()?.last()?.identity().as_ref() != Some(identity)
    {
        return None;
    }
    Some(Value::Array(files))
}
