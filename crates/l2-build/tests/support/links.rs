use std::{fs, path::Path};

// Prefer a file symlink. Without SeCreateSymbolicLinkPrivilege exercise
// the same reparse-point check on the parent via an NTFS junction.
pub fn with_link(target: &Path, link: &Path, check: impl FnOnce()) {
    let expected = fs::read(target).unwrap();
    #[cfg(unix)]
    std::os::unix::fs::symlink(target, link).unwrap();
    #[cfg(windows)]
    if let Err(e) = std::os::windows::fs::symlink_file(target, link) {
        assert_eq!(e.raw_os_error(), Some(1314), "{e}");
        let parent = link.parent().unwrap();
        let moved = parent.with_extension("junction-target");
        assert!(!moved.exists());
        fs::copy(target, link).unwrap();
        fs::rename(parent, &moved).unwrap();
        let status = std::process::Command::new("powershell.exe")
            .args(["-NoProfile", "-NonInteractive", "-Command"])
            .arg("New-Item -ItemType Junction -Path $env:L2_LINK -Target $env:L2_DIR -ErrorAction Stop | Out-Null")
            .env("L2_LINK", parent)
            .env("L2_DIR", std::path::absolute(&moved).unwrap())
            .status().unwrap();
        assert!(status.success());
        use std::os::windows::fs::MetadataExt;
        assert_ne!(
            fs::symlink_metadata(parent).unwrap().file_attributes() & 0x400,
            0
        );
        assert_eq!(fs::read(link).unwrap(), expected);
        check();
        fs::remove_dir(parent).unwrap();
        fs::rename(moved, parent).unwrap();
        fs::remove_file(link).unwrap();
        return;
    }
    assert_eq!(fs::read(link).unwrap(), expected);
    check();
    fs::remove_file(link).unwrap();
}
