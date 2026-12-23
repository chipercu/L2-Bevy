//! CLI contracts on synthetic geometry only. Never use a live project as a destination.
use serde_json::json;
use std::{fs, path::PathBuf, process::Command};

struct Scratch(PathBuf);
impl Scratch {
    fn new(name: &str) -> Self {
        let path = std::env::temp_dir().join(format!("l2-bsp-{name}-{}", std::process::id()));
        fs::create_dir(&path).unwrap();
        Self(path)
    }
    fn invoke(&self, args: &[&str], success: bool) -> String {
        let out = Command::new(env!("CARGO_BIN_EXE_l2-diagnostics"))
            .current_dir(&self.0)
            .env_remove("L2_BSP_DIAGNOSTIC_BUDGET")
            .env_remove("L2_BSP_PREVIEW_DIRECTORY")
            .env_remove("L2_BSP_HISTORY_PROBES")
            .env_remove("L2_BSP_SURFACE_POLICY")
            .args(args)
            .output()
            .unwrap();
        assert_eq!(
            out.status.success(),
            success,
            "{args:?}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        String::from_utf8(out.stdout).unwrap()
    }
    fn read(&self, file: &str) -> Vec<u8> {
        fs::read(self.0.join(file)).unwrap()
    }
}
impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn diagnose_and_audit_do_not_replace_reports() {
    let dir = Scratch::new("reports");
    dir.invoke(&["bsp-fixture", "test.bsp1"], true);
    for (cmd, file, field) in [
        ("bsp-diagnose", "diagnose.tsv", "signed_volume_ue3"),
        ("bsp-repair-audit", "audit.tsv", "vertices_after"),
    ] {
        let args = [cmd, "test.bsp1", file];
        dir.invoke(&args, true);
        let report = String::from_utf8(dir.read(file)).unwrap();
        assert!(report.lines().next().unwrap().contains(field));
        assert_eq!(report.lines().count(), 3);
        dir.invoke(&args, false);
        assert_eq!(dir.read(file), report.as_bytes());
    }
    dir.invoke(&["bsp-inspect-failures", "test.bsp1"], true);
    dir.invoke(
        &["bsp-repair-audit", "test.bsp1", "invalid.tsv", "NaN"],
        false,
    );
    assert!(!dir.0.join("invalid.tsv").exists());
    assert!(
        dir.invoke(
            &["bsp-compile-mixed", "--inspect-brush", "test.bsp1", "7"],
            true
        )
        .contains("brush=7")
    );
}

#[test]
fn compile_partition_and_query_closed_cube() {
    let dir = Scratch::new("cube");
    let mut doc = l2_export::diagnostic::fixture();
    doc["brushes"].as_array_mut().unwrap().truncate(1);
    let brush = &mut doc["brushes"][0];
    let points = [
        [0, 0, 0],
        [100, 0, 0],
        [100, 100, 0],
        [0, 100, 0],
        [0, 0, 100],
        [100, 0, 100],
        [100, 100, 100],
        [0, 100, 100],
    ];
    let faces = [
        ([0, 3, 2, 1], [0, 0, -1]),
        ([4, 5, 6, 7], [0, 0, 1]),
        ([0, 1, 5, 4], [0, -1, 0]),
        ([3, 7, 6, 2], [0, 1, 0]),
        ([0, 4, 7, 3], [-1, 0, 0]),
        ([1, 2, 6, 5], [1, 0, 0]),
    ];
    brush["polygons"] = json!(faces.map(|(ids, normal)| {
        let mut p = brush["polygons"][0].clone();
        p["normal"] = json!(normal);
        p["vertices"] = json!(ids.map(|i| points[i]));
        p
    }));
    let geometry = l2_export::diagnostic::geometry(&doc, None).unwrap();
    fs::write(dir.0.join("cube"), &geometry).unwrap();
    let mut overlay = vec![0; 60];
    overlay[..4].copy_from_slice(b"BSE1");
    overlay.extend(1u32.to_le_bytes());
    overlay.extend(7i32.to_le_bytes());
    for v in [1f64, 0., 0., 0., 1., 0., 0., 0., 1., 0., 0., 0.] {
        overlay.extend(v.to_le_bytes());
    }
    fs::write(dir.0.join("overlay"), overlay).unwrap();
    fs::write(dir.0.join("union"), [0]).unwrap();
    fs::write(dir.0.join("roles"), [0]).unwrap();
    let compile = ["bsp-compile", "cube", "overlay", "union", "mesh"];
    dir.invoke(&compile, true);
    dir.invoke(&compile, false);
    let mixed = [
        "bsp-compile-mixed",
        "cube",
        "overlay",
        "union",
        "roles",
        "out",
        "--experimental",
    ];
    dir.invoke(&mixed[..6], false);
    assert!(!dir.0.join("out").exists());
    dir.invoke(&mixed, true);
    dir.invoke(&mixed, false);
    let mut request = mixed.to_vec();
    request[5] = "repaired";
    request.extend(["--repair-source", "--checkpoint", "invalid", "checkpoints"]);
    dir.invoke(&request, false);
    assert!(!dir.0.join("checkpoints").exists());
    let identity = "aa".repeat(32);
    request[9] = &identity;
    dir.invoke(&request, true);
    request[5] = "resumed";
    request.push("union");
    dir.invoke(&request, false);
    assert!(!dir.0.join("resumed").exists());
    assert!(dir.0.join("repaired/EXPERIMENTAL_COMPLETE").is_file());
    assert_eq!(&dir.read("out/solids.bsm1")[..4], b"BSM1");
    assert_eq!(&dir.read("out/surfaces.bsm1")[..8], b"BSM1\0\0\0\0");
    assert!(dir.0.join("out/EXPERIMENTAL_COMPLETE").is_file());
    let partition = ["bsp-partition", "mesh", "cells", "2"];
    dir.invoke(&partition, true);
    dir.invoke(&partition, false);
    assert!(dir.read("cells/index.bsi1").starts_with(b"BSI1\n0 0 "));
    for file in ["mesh", "out/solids.bsm1", "cells/0_0.bsm1"] {
        let ray = [
            "bsp-collision",
            file,
            "0.2",
            "2",
            "0.3",
            "0",
            "-1",
            "0",
            "5",
        ];
        // boundary_fan emits four triangles per quad.
        let hit = dir.invoke(&ray, true);
        assert!(
            hit.contains("triangles: 24; hit: Some(Hit { distance: 1.0,"),
            "{file}: {hit}"
        );
        assert!(hit.contains("material: -9,"), "{file}: {hit}");
    }
    dir.invoke(&["bsp-partition", "mesh", "bad", "0"], false);
    dir.invoke(&["bsp-compile", "cube", "union", "union", "bad"], false);
    assert!(!dir.0.join("bad").exists());
    assert_eq!(dir.read("cube"), geometry);
}
