use super::*;
use std::fs;
const HEAD: &[u8] = b"ref: refs/heads/main\n";
const REQ: &[u8] = b"fastapi==0.1\n";
const SOURCE: &[u8] = b"import fastapi\ndef main():\n    return 1\n";
const README: &[u8] = b"synthetic note";

#[cfg(any(target_os = "linux", windows))]
#[test]
fn diagnosed_tiny_positive_and_controlled_failures() {
    let t = tempfile::tempdir().unwrap();
    let root = t.path();
    let p = root.join("sample");
    fs::create_dir_all(p.join(".git")).unwrap();
    let setup = || {
        fs::write(p.join(".git/HEAD"), HEAD).unwrap();
        fs::write(p.join("requirements.txt"), REQ).unwrap();
        fs::write(p.join("web.py"), SOURCE).unwrap();
        fs::write(p.join("README.md"), README).unwrap();
    };
    setup();
    let chain = Dir::chain(root).unwrap();
    let d = chain.last().unwrap();
    let id = d.identity().unwrap();
    let instance = d.volume_instance().unwrap();
    let diagnose = |req, entry| {
        verify_diagnosed(
            root,
            &id,
            Some(&instance),
            "sample",
            req,
            "web.py",
            entry,
            README.len() as u64,
        )
    };
    let result = diagnose(REQ.len() as u64, SOURCE.len() as u64);
    assert!(
        result.is_ok(),
        "synthetic ordinary positive: {:?}",
        result.as_ref().err()
    );
    assert_eq!(
        result.ok(),
        verify(
            root,
            &id,
            Some(&instance),
            "sample",
            REQ.len() as u64,
            "web.py",
            SOURCE.len() as u64,
            README.len() as u64
        )
    );
    let bad = verify_diagnosed(
        root,
        &id,
        Some("wrong-volume"),
        "sample",
        REQ.len() as u64,
        "web.py",
        SOURCE.len() as u64,
        README.len() as u64,
    )
    .unwrap_err();
    assert_eq!(
        bad,
        ProbeRejection::new(RejectStage::RootVolume, RejectDetail::VolumeMismatch)
    );
    let bad = diagnose(REQ.len() as u64 + 1, SOURCE.len() as u64).unwrap_err();
    assert_eq!(
        bad,
        ProbeRejection::new(
            RejectStage::RequirementsMetadata,
            RejectDetail::ObservedSizeMismatch
        )
    );
    fs::write(p.join(".git/HEAD"), b"gitdir: secret-not-followed").unwrap();
    let bad = diagnose(REQ.len() as u64, SOURCE.len() as u64).unwrap_err();
    assert_eq!(
        bad.as_json(),
        json!({"stage":"head_shape","detail":"shape_not_recognized"})
    );
    setup();
    let req = b"pip install private-package";
    fs::write(p.join("requirements.txt"), req).unwrap();
    assert_eq!(
        diagnose(req.len() as u64, SOURCE.len() as u64)
            .unwrap_err()
            .as_json(),
        json!({"stage":"requirements_shape","detail":"shape_not_recognized"})
    );
    setup();
    let entry = b"import os bogus\ndef f(!!!): pass";
    fs::write(p.join("web.py"), entry).unwrap();
    assert_eq!(
        diagnose(REQ.len() as u64, entry.len() as u64)
            .unwrap_err()
            .as_json(),
        json!({"stage":"source_shape","detail":"shape_not_recognized"})
    );
    setup();
    fs::write(p.join("web.py"), [0xff, 0xfe]).unwrap();
    assert_eq!(
        diagnose(REQ.len() as u64, 2).unwrap_err().as_json(),
        json!({"stage":"source_shape","detail":"invalid_utf8"})
    );
    setup();
    fs::remove_file(p.join("README.md")).unwrap();
    let bad = diagnose(REQ.len() as u64, SOURCE.len() as u64).unwrap_err();
    assert_eq!(bad.stage, RejectStage::ReadmeMetadata);
    assert!(!bad.as_json().to_string().contains("README"));
}
