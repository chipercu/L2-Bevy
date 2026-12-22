//! USX selection for a regional inventory. No file paths or payloads cross this boundary.
use std::collections::HashMap;
use std::io::{self, Error, Read, Write};

fn word(input: &mut impl Read) -> io::Result<u32> {
    let mut bytes = [0; 4];
    input.read_exact(&mut bytes)?;
    Ok(u32::from_le_bytes(bytes))
}

/// Little-endian u32: source count, row count, then (one-based source, export ref)
/// for each row. (0,0) is outside the external USX inventory. Emit a length
/// and zero-based row indices for each source, including empty sources.
pub fn export(mut input: impl Read, mut output: impl Write) -> io::Result<()> {
    let sources = word(&mut input)?;
    let rows = word(&mut input)?;
    if sources > 65536 || rows > 1_000_000 {
        return Err(Error::other("USX plan too large"));
    }
    let mut groups = vec![Vec::new(); sources as usize];
    let mut positions = HashMap::new();
    for row in 0..rows {
        let source = word(&mut input)?;
        let reference = word(&mut input)?;
        if (source, reference) == (0, 0) {
            continue;
        }
        if source == 0 || source > sources || reference == 0 || reference > i32::MAX as u32 {
            return Err(Error::other("Invalid USX plan row"));
        }
        let group = &mut groups[source as usize - 1];
        // Preserve JS Map ordering: first occurrence sets order, last supplies metadata.
        let index = *positions.entry((source, reference)).or_insert_with(|| {
            group.push(row);
            group.len() - 1
        });
        group[index] = row;
    }
    if input.read(&mut [0])? != 0 {
        return Err(Error::other("Trailing USX plan data"));
    }
    for group in groups {
        output.write_all(&(group.len() as u32).to_le_bytes())?;
        for row in group {
            output.write_all(&row.to_le_bytes())?;
        }
    }
    output.flush()
}

#[cfg(test)]
mod tests {
    use super::*;
    fn bytes(words: &[u32]) -> Vec<u8> {
        words.iter().flat_map(|n| n.to_le_bytes()).collect()
    }
    #[test]
    fn orders_by_source_then_first_reference() {
        let input = bytes(&[3, 6, 3, 2, 1, 7, 0, 0, 1, 2, 1, 7, 3, 9]);
        let mut output = Vec::new();
        export(&input[..], &mut output).unwrap();
        assert_eq!(output, bytes(&[2, 4, 3, 0, 2, 0, 5]));
    }
    #[test]
    fn invalid_request_never_emits_partial_plan() {
        for input in [
            &[65537, 0][..],
            &[1, 1000001],
            &[1, 1, 1],
            &[1, 0, 1],
            &[1, 1, 2, 1],
            &[1, 1, 0, 1],
            &[1, 1, 1, 0],
            &[1, 1, 1, u32::MAX],
        ] {
            let mut output = Vec::new();
            assert!(export(&bytes(input)[..], &mut output).is_err());
            assert!(output.is_empty());
        }
    }
}
