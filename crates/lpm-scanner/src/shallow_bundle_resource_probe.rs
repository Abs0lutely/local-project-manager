//! Candidate-local fallback. All resource directories must already have been
//! observed by the shallow walk. No recursive walk, no model payload reads.
use super::{anchored, checked_file, key, model_resource_path, same_volume, under};
use crate::{pinned::Dir, relative};
use serde_json::{json, Value};
use std::{
    fs,
    io::{Read, Seek, SeekFrom},
    path::Path,
};

pub(super) const DIR_LIMIT: usize = 4;
const ENTRY_LIMIT: usize = 48;
const HEADER_LIMIT: usize = 3;
const BYTE_LIMIT: usize = 4096;
fn u16l(b: &[u8], i: usize) -> u16 {
    u16::from_le_bytes([b[i], b[i + 1]])
}
fn u32l(b: &[u8], i: usize) -> u32 {
    u32::from_le_bytes(b[i..i + 4].try_into().unwrap())
}
pub fn resource_dir(path: &str) -> bool {
    let Some(leaf) = path.rsplit('/').next() else {
        return false;
    };
    relative(path)
        && matches!(
            key(leaf).as_str(),
            "models" | "pretrained_models" | "model_weights" | "checkpoints"
        )
        && !path.split('/').any(|p| {
            matches!(
                key(p).as_str(),
                "node_modules"
                    | ".git"
                    | ".venv"
                    | "venv"
                    | "vendor"
                    | "plugins"
                    | "cache"
                    | "caches"
                    | "site-packages"
                    | "__pycache__"
                    | "target"
            )
        })
}
fn read<R: Read + Seek, const N: usize>(r: &mut R, n: &mut usize, offset: u64) -> Option<[u8; N]> {
    if n.checked_add(N)? > BYTE_LIMIT {
        return None;
    }
    let mut b = [0; N];
    r.seek(SeekFrom::Start(offset)).ok()?;
    *n += N;
    r.read_exact(&mut b).ok()?;
    Some(b)
}
fn name<R: Read + Seek>(r: &mut R, n: &mut usize, offset: u64, len: usize) -> Option<String> {
    if !(1..=256).contains(&len) || n.checked_add(len)? > BYTE_LIMIT {
        return None;
    }
    let mut b = [0; 256];
    r.seek(SeekFrom::Start(offset)).ok()?;
    *n += len;
    r.read_exact(&mut b[..len]).ok()?;
    let s = std::str::from_utf8(&b[..len]).ok()?;
    (relative(s) && s.is_ascii() && !s.contains('\\')).then(|| s.to_owned())
}
// Deliberately restricted to ZIP32-addressable, comment-free PyTorch-shaped
// checkpoints. Do not deserialize pickle or read any entry's contents.
fn torch_structure<R: Read + Seek>(r: &mut R, len: u64, bytes: &mut usize) -> Option<()> {
    if len > u32::MAX as u64 {
        return None;
    }
    let ep = len.checked_sub(22)?;
    let e = read::<_, 22>(r, bytes, ep)?;
    if &e[..4] != b"PK\x05\x06" || u16l(&e, 4) != 0 || u16l(&e, 6) != 0 || u16l(&e, 20) != 0 {
        return None;
    }
    let count = u16l(&e, 10);
    if count < 2 || count == u16::MAX || u16l(&e, 8) != count {
        return None;
    }
    let start = u32l(&e, 16) as u64;
    let end = start.checked_add(u32l(&e, 12) as u64)?;
    if end != ep {
        if end.checked_add(76)? != ep {
            return None;
        }
        let z = read::<_, 56>(r, bytes, end)?;
        let locator = read::<_, 20>(r, bytes, end + 56)?;
        let u64at = |b: &[u8], i: usize| u64::from_le_bytes(b[i..i + 8].try_into().unwrap());
        if &z[..4] != b"PK\x06\x06"
            || u64at(&z, 4) != 44
            || u32l(&z, 16) != 0
            || u32l(&z, 20) != 0
            || u64at(&z, 24) != u64::from(count)
            || u64at(&z, 32) != u64::from(count)
            || u64at(&z, 40) != end - start
            || u64at(&z, 48) != start
            || &locator[..4] != b"PK\x06\x07"
            || u64at(&locator, 8) != end
            || u32l(&locator, 4) != 0
            || u32l(&locator, 16) != 1
        {
            return None;
        }
    }
    let mut p = start;
    let (mut pickle, mut tensor) = (None, None);
    for _ in 0..count.min(24) {
        if p.checked_add(46)? > end {
            return None;
        }
        let h = read::<_, 46>(r, bytes, p)?;
        if &h[..4] != b"PK\x01\x02" || u16l(&h, 34) != 0 {
            return None;
        }
        let namelen = u16l(&h, 28) as usize;
        let next =
            p.checked_add(46 + namelen as u64 + u64::from(u16l(&h, 30)) + u64::from(u16l(&h, 32)))?;
        if next > end {
            return None;
        }
        let path = name(r, bytes, p + 46, namelen)?;
        p = next;
        let Some((namespace, item)) = path.split_once('/') else {
            continue;
        };
        let is_pickle = item == "data.pkl";
        if !is_pickle
            && !item
                .strip_prefix("data/")
                .is_some_and(|s| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit()))
        {
            continue;
        }
        let csize = u32l(&h, 20);
        let usize_ = u32l(&h, 24);
        let flags = u16l(&h, 8);
        let method = u16l(&h, 10);
        if csize == 0
            || usize_ == 0
            || csize == u32::MAX
            || usize_ == u32::MAX
            || flags & 1 != 0
            || !matches!(method, 0 | 8)
        {
            return None;
        }
        let local = u64::from(u32l(&h, 42));
        if local + 30 > start {
            return None;
        }
        let lh = read::<_, 30>(r, bytes, local)?;
        if &lh[..4] != b"PK\x03\x04"
            || u16l(&lh, 6) != flags
            || u16l(&lh, 8) != method
            || usize::from(u16l(&lh, 26)) != namelen
        {
            return None;
        }
        if local + 30 + namelen as u64 + u64::from(u16l(&lh, 28)) + u64::from(csize) > start
            || name(r, bytes, local + 30, namelen)? != path
        {
            return None;
        }
        let slot = if is_pickle { &mut pickle } else { &mut tensor };
        if slot.is_none() {
            *slot = Some(namespace.to_string())
        }
        if pickle.is_some() && pickle == tensor {
            return Some(());
        }
    }
    None
}
pub(super) fn probe(
    base: &Path,
    chain: &[Dir],
    root: &Value,
    instance: &str,
    dirs: &[String],
    declared: Option<&str>,
    tool: bool,
) -> Option<(String, u64, Value, Value)> {
    let mut checked = 0;
    let mut all_reads = 0;
    for (n, rel) in dirs.iter().take(DIR_LIMIT).enumerate() {
        if !resource_dir(rel) {
            continue;
        }
        let explicit_dir = declared.is_some_and(|d| {
            let d = key(d);
            let r = key(rel);
            d == r || under(&r, &d) || under(&d, &r)
        });
        if !tool && !explicit_dir {
            continue;
        }
        let Ok(dc) = Dir::chain(&base.join(rel)) else {
            continue;
        };
        let Some(dir) = dc.last() else { continue };
        if !anchored(&dc, chain) || !same_volume(dir, root, instance) {
            continue;
        }
        let Ok(ds) = dir.stable_stamp() else { continue };
        let Ok(entries) = fs::read_dir(dir.access()) else {
            continue;
        };
        // Do not sort/allocate an unbounded listing: refuse over-budget directories.
        let mut names = Vec::new();
        let mut complete = true;
        for (i, e) in entries.take(ENTRY_LIMIT + 1).enumerate() {
            if i == ENTRY_LIMIT {
                complete = false;
                break;
            }
            let Ok(e) = e else {
                complete = false;
                break;
            };
            let Some(n) = e.file_name().to_str().map(str::to_owned) else {
                continue;
            };
            if n.contains(['/', '\\', ':']) || !relative(&n) {
                continue;
            }
            let k = key(&n);
            if !k.ends_with(".ckpt") && !k.ends_with(".pth") && !k.ends_with(".pt") {
                continue;
            }
            let path = format!("{rel}/{n}");
            if !tool
                && !declared.is_some_and(|d| key(&path) == key(d) || under(&key(&path), &key(d)))
            {
                continue;
            }
            if model_resource_path(&path) {
                names.push((path, n))
            }
        }
        if !complete || dir.stable_stamp().ok().as_ref() != Some(&ds) {
            continue;
        }
        names.sort();
        for (path, basename) in names {
            if checked == HEADER_LIMIT {
                return None;
            }
            let Ok(st) = dir.regular_stamp(&basename) else {
                continue;
            };
            let Some(size) = st["size"].as_u64() else {
                continue;
            };
            if size < 22 {
                continue;
            }
            let Some((d, nm, fs)) = checked_file(base, chain, root, instance, &path, size) else {
                continue;
            };
            if fs != st {
                continue;
            }
            let Ok(mut f) = d.regular(&nm) else { continue };
            if crate::pinned::stable_stamp(&f, false).ok().as_ref() != Some(&fs) {
                continue;
            }
            checked += 1;
            let mut bytes = 0;
            let valid = torch_structure(&mut f, size, &mut bytes).is_some();
            all_reads += bytes;
            if !valid
                || crate::pinned::stable_stamp(&f, false).ok().as_ref() != Some(&fs)
                || d.regular_stamp(&nm).ok().as_ref() != Some(&fs)
                || dir.stable_stamp().ok().as_ref() != Some(&ds)
            {
                continue;
            }
            return Some((
                path,
                size,
                fs,
                json!({"policy":"observed_model_folder_pytorch_metadata_v1","directories_considered":n+1,"headers_checked":checked,"metadata_bytes_read":all_reads,"model_payload_read":false}),
            ));
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{self, Cursor};
    fn w16(v: &mut Vec<u8>, x: u16) {
        v.extend(x.to_le_bytes())
    }
    fn w32(v: &mut Vec<u8>, x: u32) {
        v.extend(x.to_le_bytes())
    }
    // The payload range recorder fails the test on any attempted payload read.
    struct MetadataOnly {
        cur: Cursor<Vec<u8>>,
        ranges: Vec<std::ops::Range<u64>>,
    }
    impl Read for MetadataOnly {
        fn read(&mut self, b: &mut [u8]) -> io::Result<usize> {
            let p = self.cur.position();
            assert!(self
                .ranges
                .iter()
                .all(|r| p + b.len() as u64 <= r.start || p >= r.end));
            self.cur.read(b)
        }
    }
    impl Seek for MetadataOnly {
        fn seek(&mut self, s: SeekFrom) -> io::Result<u64> {
            self.cur.seek(s)
        }
    }
    fn archive(names: &[&str]) -> MetadataOnly {
        let (mut data, mut central, mut ranges) = (Vec::new(), Vec::new(), Vec::new());
        for n in names {
            let n = n.as_bytes();
            let local = data.len() as u32;
            data.extend(b"PK\x03\x04");
            w16(&mut data, 20);
            data.extend([0u8; 12]);
            w32(&mut data, 8);
            w32(&mut data, 8);
            w16(&mut data, n.len() as u16);
            w16(&mut data, 0);
            data.extend(n);
            let first = data.len() as u64;
            data.extend(b"redacted");
            ranges.push(first..first + 8);
            central.extend(b"PK\x01\x02");
            w16(&mut central, 20);
            w16(&mut central, 20);
            central.extend([0u8; 12]);
            w32(&mut central, 8);
            w32(&mut central, 8);
            w16(&mut central, n.len() as u16);
            central.extend([0u8; 12]);
            w32(&mut central, local);
            central.extend(n);
        }
        let off = data.len() as u32;
        data.extend(&central);
        data.extend(b"PK\x05\x06");
        data.extend([0; 4]);
        w16(&mut data, names.len() as u16);
        w16(&mut data, names.len() as u16);
        w32(&mut data, central.len() as u32);
        w32(&mut data, off);
        w16(&mut data, 0);
        MetadataOnly {
            cur: Cursor::new(data),
            ranges,
        }
    }
    fn check(names: &[&str]) -> bool {
        let mut f = archive(names);
        let n = f.cur.get_ref().len() as u64;
        let mut bytes = 0;
        let ok = torch_structure(&mut f, n, &mut bytes).is_some();
        assert!(bytes <= BYTE_LIMIT);
        ok
    }
    #[test]
    fn s4b_metadata_window_never_reads_model_payload() {
        assert!(check(&[
            "archive/data.pkl",
            "archive/byteorder",
            "archive/data/0"
        ]));
        assert!(check(&["root/data/74", "root/data.pkl"]));
    }
    #[test]
    fn s4b_rejects_fake_and_unrelated_container_members() {
        for ns in [
            &["a/data.pkl", "b/data/0"][..],
            &["a/data.pkl", "a/code.txt"],
            &["data.pkl", "data/0"],
            &["a/data.pkl", "a/data/../../outside"],
            &["a/data.pkl", "a/data/0.exe"],
            &[],
        ] {
            assert!(!check(ns));
        }
        let mut plain = Cursor::new(vec![65; 512]);
        assert!(torch_structure(&mut plain, 512, &mut 0).is_none());
    }
    #[test]
    fn s4b_only_known_relative_observed_resource_folders() {
        for x in ["models", "app/data/PRETRAINED_MODELS", "assets/checkpoints"] {
            assert!(resource_dir(x))
        }
        for x in [
            "../models",
            "other/vendor/models",
            "app/plugins/models",
            "data",
            "resources.txt",
            "/external/models",
            r"C:\models",
            "models/tools",
            "a/.git/models",
            "model.py",
        ] {
            assert!(!resource_dir(x), "{x}")
        }
    }

    #[test]
    fn s4b_candidate_local_deep_checkpoint_and_nonpromotions() {
        use std::{collections::BTreeMap, fs};
        let t = tempfile::tempdir().unwrap();
        let root = t.path();
        let shell = root.join("a/package");
        let model = shell.join("app/pretrained_models");
        fs::create_dir_all(&model).unwrap();
        fs::create_dir_all(shell.join("runtime")).unwrap();
        let data = b"runtime\\python.exe webui.py --model-dir app/pretrained_models";
        fs::write(shell.join("start.cmd"), data).unwrap();
        fs::write(shell.join("webui.py"), b"private").unwrap();
        let mut pe = [0u8; 256];
        pe[..2].copy_from_slice(b"MZ");
        pe[60..64].copy_from_slice(&64u32.to_le_bytes());
        pe[64..68].copy_from_slice(b"PE\0\0");
        pe[68..70].copy_from_slice(&0x8664u16.to_le_bytes());
        pe[70..72].copy_from_slice(&1u16.to_le_bytes());
        pe[84..86].copy_from_slice(&2u16.to_le_bytes());
        pe[88..90].copy_from_slice(&0x20bu16.to_le_bytes());
        fs::write(shell.join("runtime/python.exe"), pe).unwrap();
        let roots = Dir::chain(root).unwrap();
        let id = roots.last().unwrap().identity().unwrap();
        let vol = roots.last().unwrap().volume_instance().unwrap();
        let launchers = vec![("start.cmd".to_owned(), data.len() as u64)];
        let members = BTreeMap::from([
            (
                "runtime/python.exe".to_owned(),
                ("runtime/python.exe".to_owned(), 256),
            ),
            ("webui.py".to_owned(), ("webui.py".to_owned(), 7)),
        ]);
        let run = |dirs: &[String], f: &BTreeMap<String, (String, u64)>| {
            super::super::observe(root, &id, &vol, "a/package", &launchers, f, dirs).unwrap()
        };
        let dirs = vec!["app/pretrained_models".to_owned()];
        assert_eq!(run(&dirs, &members)["status"], "pending"); // named but empty
        assert_eq!(
            run(&["missing/models".into()], &members)["status"],
            "pending"
        );
        fs::write(
            model.join("fake.ckpt"),
            b"arbitrary text with a model extension",
        )
        .unwrap();
        assert_eq!(run(&dirs, &members)["status"], "pending");
        let checkpoint = archive(&["namespace/data.pkl", "namespace/data/0"])
            .cur
            .into_inner();
        fs::write(model.join("real.pth"), checkpoint).unwrap();
        let good = run(&dirs, &members);
        assert_eq!(good["status"], "verified");
        assert_eq!(
            good["resource"]["relative_path"],
            "app/pretrained_models/real.pth"
        );
        assert_eq!(good["resource_probe"]["model_payload_read"], false);
        assert_eq!(
            run(&["../package/app/pretrained_models".into()], &members)["status"],
            "pending"
        );
        let multi = BTreeMap::from([
            ("one.exe".into(), ("one.exe".into(), 42)),
            ("java.exe".into(), ("java.exe".into(), 256)),
        ]);
        assert_eq!(
            run(&dirs, &multi)["reason"],
            "ai_bundle_static_binding_unconfirmed"
        );
        // No directory not emitted by shallow inventory may be inferred.
        assert_eq!(run(&[], &members)["status"], "pending");
    }
}
