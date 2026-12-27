use super::*;
use std::fs;
#[test]
fn lexical_facts_reject_comments_strings_and_invalid_requirements() {
    assert!(requirements_structure(
        "# comment\nfastapi==0.1\nuvicorn>=0.2,<1\n"
    ));
    for s in [
        "",
        "# requests",
        "pip install foo",
        "-r other.txt",
        "https://host/file",
        "package @ https://host",
    ] {
        assert!(!requirements_structure(s));
    }
    assert!(python_structure(
        "from fastapi import FastAPI\n\ndef serve():\n    return 1\n"
    ));
    assert!(python_structure("import os, sys as system\nfrom fastapi import FastAPI as API\nasync def route(name: str = \"ready\") -> str:\n    return name\n"));
    assert!(python_structure("from fastapi import (FastAPI, Request,)\n\ndef main():\n    \"docstring\"\n    app.run()\n"));
    for s in [
        "import os bogus\ndef f(): not python ???\n",
        "import os\ndef f(!!!): pass\n",
        "import os\ndef f(): not python ???\n",
        "from os import path bogus\ndef f(): pass\n",
        "import os\ndef f(): return hello world\n",
        "import os\ndef f(): random broken words\n",
        "# import x\n# def f():\n",
        "\"\"\"import x\ndef f():\n    pass\n\"\"\"",
        "text = 'import x'\n# def f():\n",
        "import x\ndef f():\n",
        "from broken\ndef f(): pass",
        "import x\ntext = \"\"\"def f(): pass\"\"\"",
    ] {
        assert!(!python_structure(s), "false structural positive");
    }
    assert!(valid_head("ref: refs/heads/main\n"));
    assert!(valid_head("a".repeat(40).as_str()));
    for s in [
        "",
        "ref: ../elsewhere",
        "gitdir: ../outside",
        "ref: refs/heads/../elsewhere",
    ] {
        assert!(!valid_head(s));
    }
}
#[cfg(any(target_os = "linux", windows))]
#[test]
fn actual_pinned_files_and_observed_size() {
    let t = tempfile::tempdir().unwrap();
    let root = t.path();
    let p = root.join("example");
    fs::create_dir_all(p.join(".git")).unwrap();
    let req = b"fastapi==0.1\n";
    let source = b"import fastapi\ndef main():\n    return 1\n";
    fs::write(p.join(".git/HEAD"), b"ref: refs/heads/main\n").unwrap();
    fs::write(p.join("requirements.txt"), req).unwrap();
    fs::write(p.join("web.py"), source).unwrap();
    fs::write(p.join("README.md"), b"private readme").unwrap();
    let chain = Dir::chain(root).unwrap();
    let id = chain.last().unwrap().identity().unwrap();
    let probe = || {
        verify(
            root,
            &id,
            None,
            "example",
            req.len() as u64,
            "web.py",
            source.len() as u64,
            14,
        )
    };
    let result = probe().unwrap();
    assert_eq!(
        result["source_entry"]["witness"]["sha256"],
        format!("{:x}", Sha256::digest(source))
    );
    assert!(
        !result.to_string().contains("return 1") && !result.to_string().contains("private readme")
    );
    assert!(verify(
        root,
        &id,
        None,
        "../example",
        req.len() as u64,
        "web.py",
        source.len() as u64,
        14
    )
    .is_none());
    assert!(verify(
        root,
        &id,
        None,
        "example",
        req.len() as u64,
        "other.py",
        source.len() as u64,
        14
    )
    .is_none());
    fs::write(p.join("requirements.txt"), b"").unwrap();
    assert!(probe().is_none());
    fs::write(p.join("requirements.txt"), req).unwrap();
    fs::write(p.join("web.py"), b"changed").unwrap();
    assert!(probe().is_none());
    #[cfg(unix)]
    {
        fs::remove_file(p.join("web.py")).unwrap();
        let outside = root.join("outside.py");
        fs::write(&outside, source).unwrap();
        std::os::unix::fs::symlink(&outside, p.join("web.py")).unwrap();
        assert!(probe().is_none());
    }
}
