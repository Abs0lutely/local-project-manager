use super::*;

#[test]
fn accepts_ordinary_root_components_only() {
    for root in ["X:\\", "x:/"] {
        assert!(is_windows_drive_root(Path::new(root)), "{root}");
    }
    for path in [
        "X:",
        "X:Product",
        "X:\\Product",
        "X:\\Product\\",
        "X:\\Product\\..",
        "\\",
        r"\\server\share\",
        r"\\?\X:\",
        r"\\?\X:\Product",
    ] {
        assert!(!is_windows_drive_root(Path::new(path)), "{path}");
    }
}
