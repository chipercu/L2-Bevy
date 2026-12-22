//! Regional and whole-package USX imports share the same diagnostic policy.
use l2_mesh::MeshNotes;
use std::io::{self, Read, Write};

const FIRE: &str = "f35de0cf513c389e9fed3ef54bb9cf1426a186d71099be49a48351cb0102076d";
const CAP: &str = "e9cd5ad6d2733bbf84c0ed94665a4754822da1f004e5db00be05823eadc1f720";

// Source::mesh has already verified Engine.StaticMesh before exposing a path.
pub(crate) fn excluded(hash: &str, id: i32, path: Option<&str>, reason: &str) -> bool {
    reason == "non-finite UV"
        && matches!(
            (hash, id, path),
            (FIRE, 32, Some("FX_E_S.Flameset.fx_e_fire_ani10"))
                | (CAP, 4, Some("Steel_castle_Ctower_S.Iron_C_side_cap"))
        )
}

pub(crate) fn warnings(n: &MeshNotes) -> String {
    let mut lines = Vec::new();
    if n.corrected > 0 {
        lines.push(format!("границы секций по индексам: {}", n.corrected));
    }
    if !n.partial_uv.is_empty() {
        let channels = n
            .partial_uv
            .iter()
            .map(|&[i, count]| {
                let action = if i < n.channels {
                    "восстановлен"
                } else {
                    "пропущен"
                };
                format!("{action} UV{i} ({count}/{})", n.vertices)
            })
            .collect::<Vec<_>>()
            .join(", ");
        lines.push(format!("неполные исходные UV: {channels}"));
    }
    for (title, count) in [
        ("сохранено направление коротких нормалей", n.preserved_short),
        ("нормали по треугольникам", n.generated),
        (
            "нулевые нормали без треугольников ненулевой площади",
            n.unused_zero,
        ),
    ] {
        if count > 0 {
            lines.push(format!("{title}: {count}"));
        }
    }
    lines.join("\n")
}

/// Each row: status byte, warning length, payload length (u32 LE), UTF-8
/// warning lines, then GLB or UTF-8 reason. No rows for transport errors.
pub fn export(file: &str, hash: &str, input: impl Read, mut out: impl Write) -> io::Result<()> {
    l2_mesh::visit(file, hash, input, |id, path, result| {
        let (status, notes, data) = match result {
            Ok((bytes, n)) => (0, warnings(&n), bytes),
            Err(reason) => {
                let (status, notes) = if excluded(hash, id, path, reason) {
                    (
                        2,
                        String::from("исключено из импорта: повреждён UV0 (ADR 146)"),
                    )
                } else {
                    (1, String::new())
                };
                (status, notes, format!("Invalid USX {reason}").into_bytes())
            }
        };
        out.write_all(&[status])?;
        out.write_all(&(notes.len() as u32).to_le_bytes())?;
        out.write_all(&(data.len() as u32).to_le_bytes())?;
        out.write_all(notes.as_bytes())?;
        out.write_all(&data)
    })?;
    out.flush()
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn exclusions_require_exact_identity_and_failure() {
        let path = Some("FX_E_S.Flameset.fx_e_fire_ani10");
        assert!(excluded(FIRE, 32, path, "non-finite UV"));
        assert!(excluded(
            CAP,
            4,
            Some("Steel_castle_Ctower_S.Iron_C_side_cap"),
            "non-finite UV"
        ));
        assert!(!excluded(CAP, 32, path, "non-finite UV"));
        assert!(!excluded(FIRE, 31, path, "non-finite UV"));
        assert!(!excluded(FIRE, 32, None, "non-finite UV"));
        assert!(!excluded(FIRE, 32, Some("other"), "non-finite UV"));
        assert!(!excluded(FIRE, 32, path, "UV count"));
    }
    #[test]
    fn diagnostics_keep_channel_order_and_filter_zero_counts() {
        let n = MeshNotes {
            corrected: 1,
            partial_uv: vec![[1, 7], [2, 3]],
            channels: 2,
            vertices: 10,
            preserved_short: 0,
            generated: 2,
            unused_zero: 0,
        };
        assert_eq!(
            warnings(&n),
            "границы секций по индексам: 1\nнеполные исходные UV: восстановлен UV1 (7/10), пропущен UV2 (3/10)\nнормали по треугольникам: 2"
        );
    }
    #[test]
    fn malformed_batch_is_fatal() {
        let mut out = Vec::new();
        assert!(export("test.usx", FIRE, &[0; 8][..], &mut out).is_err());
        assert!(out.is_empty());
    }
}
