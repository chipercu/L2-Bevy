use std::process::{Command, Stdio};

#[test]
fn truncated_export_requests_fail_without_output() {
    for mode in ["--placements", "--compile-meshes", "--material-map"] {
        let output = Command::new(env!("CARGO_BIN_EXE_asset-index"))
            .arg(mode)
            .stdin(Stdio::null())
            .output()
            .unwrap();
        assert!(!output.status.success(), "{mode}");
        assert!(output.stdout.is_empty(), "{mode}");
    }
}
