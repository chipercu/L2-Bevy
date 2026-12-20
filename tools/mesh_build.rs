//! Build L2M1 from the verified, tightly packed GLB render stream.
//! Frames arrive over stdin. No source filename is opened by this command.
use crate::asset_package::registry::{asset_id, qualified_id};
use std::io::{self, Error, Read, Write};

fn word(input: &mut impl Read) -> io::Result<u32> {
    let mut b = [0; 4];
    input.read_exact(&mut b)?;
    Ok(u32::from_le_bytes(b))
}

fn compile(meta: &str, bin: &[u8]) -> io::Result<Vec<u8>> {
    let invalid = || Error::other("Invalid mesh record");
    let mut fields = meta.split('\t');
    let name = fields.next().ok_or_else(invalid)?;
    let id = if let Some((path, qualifier)) = name.split_once('\0') {
        let (sha, n) = qualifier.split_once('\0').ok_or_else(invalid)?;
        let reference: i32 = n.parse().map_err(|_| invalid())?;
        if sha.len() != 64 || !sha.bytes().all(|b| b.is_ascii_hexdigit()) || reference < 1 {
            return Err(invalid());
        }
        qualified_id(path, sha, reference)
    } else {
        asset_id(name)
    };
    let read_id = |s: &str| u64::from_str_radix(s, 16).map_err(|_| invalid());
    let number = |s: &str| s.parse::<u32>().map_err(|_| invalid());
    if read_id(fields.next().ok_or_else(invalid)?)? != id {
        return Err(Error::other("Mesh AssetId mismatch"));
    }
    let n = number(fields.next().ok_or_else(invalid)?)?;
    let count = number(fields.next().ok_or_else(invalid)?)?;
    if !(3..=65536).contains(&n) || !(3..=3_000_000).contains(&count) || count % 3 != 0 {
        return Err(invalid());
    }
    let end = (32 * n + (2 * count).next_multiple_of(4)) as usize;
    let extra = bin.get(end..).ok_or_else(invalid)?;
    let stride = n as usize * 8;
    if extra.len() % stride != 0
        || extra.len() > 3 * stride
        || extra
            .chunks_exact(4)
            .any(|b| !f32::from_le_bytes(b.try_into().unwrap()).is_finite())
    {
        return Err(invalid());
    }
    let mut bounds = [
        f32::INFINITY,
        f32::INFINITY,
        f32::INFINITY,
        f32::NEG_INFINITY,
        f32::NEG_INFINITY,
        f32::NEG_INFINITY,
    ];
    let (attributes, indices) = bin.split_at(n as usize * 32);
    for (i, bytes) in attributes.chunks_exact(4).enumerate() {
        let v = f32::from_le_bytes(bytes.try_into().unwrap());
        if !v.is_finite() {
            return Err(Error::other("Non-finite mesh attribute"));
        }
        if i < n as usize * 3 {
            bounds[i % 3] = bounds[i % 3].min(v);
            bounds[3 + i % 3] = bounds[3 + i % 3].max(v);
        }
    }
    for b in indices.chunks_exact(2).take(count as usize) {
        if u32::from(u16::from_le_bytes([b[0], b[1]])) >= n {
            return Err(Error::other("Mesh index out of range"));
        }
    }
    let slots = fields.clone().count();
    if !(1..=1024).contains(&slots) {
        return Err(invalid());
    }
    let mut out = Vec::with_capacity(48 + 24 * slots + bin.len());
    out.extend(b"L2M1");
    out.extend(id.to_le_bytes());
    for v in [n, count, slots as u32] {
        out.extend(v.to_le_bytes());
    }
    for v in bounds {
        out.extend(v.to_le_bytes());
    }
    let mut end = 0;
    for (slot, field) in fields.enumerate() {
        let mut f = field.split(',');
        let first = number(f.next().ok_or_else(invalid)?)?;
        let length = number(f.next().ok_or_else(invalid)?)?;
        let dep = match f.next().ok_or_else(invalid)? {
            "" => None,
            value => Some(read_id(value)?),
        };
        // An unused slot can have first=0 even between populated sections.
        if f.next().is_some()
            || length % 3 != 0
            || length > count - end
            || (length != 0 && first != end)
        {
            return Err(Error::other("Invalid mesh sections"));
        }
        end += length;
        for v in [slot as u32, first, length, u32::from(dep.is_some())] {
            out.extend(v.to_le_bytes());
        }
        out.extend(dep.unwrap_or_default().to_le_bytes());
    }
    if end != count {
        return Err(Error::other("Incomplete mesh sections"));
    }
    out.extend(bin);
    Ok(out)
}

pub fn export() -> io::Result<()> {
    let mut input = io::stdin().lock();
    let mut output = io::stdout().lock();
    loop {
        let size = word(&mut input)? as usize;
        if size == 0 {
            return output.flush();
        }
        if size > 128 * 1024 {
            return Err(Error::other("Mesh metadata limit"));
        }
        let mut metadata = vec![0; size];
        input.read_exact(&mut metadata)?;
        let len = word(&mut input)? as usize;
        if len > 16 * 1024 * 1024 {
            return Err(Error::other("Mesh stream limit"));
        }
        let mut bin = vec![0; len];
        input.read_exact(&mut bin)?;
        let result = compile(std::str::from_utf8(&metadata).map_err(Error::other)?, &bin)?;
        output.write_all(&(result.len() as u32).to_le_bytes())?;
        output.write_all(&result)?;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn preserves_stream_empty_slots_and_shared_targets() {
        let meta = format!(
            "Test.Mesh\t{:016x}\t3\t6\t0,3,ab\t0,0,\t3,3,ab",
            asset_id("test.mesh")
        );
        let mut bin = vec![0u8; 108];
        bin[..4].copy_from_slice(&(-2f32).to_le_bytes());
        let output = compile(&meta, &bin).unwrap();
        assert_eq!(&output[..4], b"L2M1");
        assert_eq!(&output[24..28], &(-2f32).to_le_bytes());
        assert_eq!(&output[64..72], &0xabu64.to_le_bytes());
        assert_eq!(&output[112..120], &output[64..72]);
        assert_eq!(&output[120..], bin);
        for bad in [
            meta.replace("Test.Mesh", "Test.New"),
            meta.replace("3,3,ab", "2,3,ab"),
            meta.replace("0,3,ab", "0,0,ab"),
        ] {
            assert!(compile(&bad, &bin).is_err());
        }
        assert!(compile(&meta, &bin[1..]).is_err());
        let mut uv = bin.clone();
        uv.extend([0; 48]);
        assert_eq!(&compile(&meta, &uv).unwrap()[120..], uv);
        uv.extend(f32::NAN.to_le_bytes());
        assert!(compile(&meta, &uv).is_err());
        uv.extend([0; 20]);
        assert!(compile(&meta, &uv).is_err());
        bin[96] = 3;
        assert!(compile(&meta, &bin).is_err());
        bin[96] = 0;
        bin[40..44].copy_from_slice(&f32::NAN.to_le_bytes());
        assert!(compile(&meta, &bin).is_err());
    }
}
