use super::*;
pub(super) struct Binary {
    pub doc: V,
    data: Vec<u8>,
}
impl Binary {
    pub fn new() -> Self {
        Self {
            doc: json!({"asset":{"version":"2.0","generator":"l2-bevy editor"},"accessors":[],"bufferViews":[]}),
            data: vec![],
        }
    }
    pub fn view(&mut self, data: &[u8]) -> usize {
        let views = self.doc["bufferViews"].as_array_mut().unwrap();
        views.push(json!({"buffer":0,"byteOffset":self.data.len(),"byteLength":data.len()}));
        self.data.extend(data);
        self.data.resize(self.data.len().next_multiple_of(4), 0);
        views.len() - 1
    }
    pub fn floats<const N: usize>(
        &mut self,
        rows: impl IntoIterator<Item = [f64; N]>,
        bounds: bool,
    ) -> R<usize> {
        let kind = match N {
            1 => "SCALAR",
            2 => "VEC2",
            3 => "VEC3",
            4 => "VEC4",
            16 => "MAT4",
            _ => return Err("accessor width".into()),
        };
        let mut lo = [f32::INFINITY; N];
        let mut hi = [f32::NEG_INFINITY; N];
        let mut data = vec![];
        for row in rows {
            for (i, x) in row.into_iter().enumerate() {
                let x = x as f32;
                check(x.is_finite(), "invalid accessor")?;
                lo[i] = lo[i].min(x);
                hi[i] = hi[i].max(x);
                data.extend(x.to_le_bytes());
            }
        }
        check(!data.is_empty(), "empty accessor")?;
        let mut item = json!({"type":kind,"count":data.len()/(4*N),"componentType":5126,"bufferView":self.view(&data)});
        if bounds {
            item["min"] = json!(lo.map(f64::from).as_slice());
            item["max"] = json!(hi.map(f64::from).as_slice());
        }
        self.accessor(item)
    }
    pub fn shorts<const N: usize>(
        &mut self,
        rows: impl IntoIterator<Item = [usize; N]>,
    ) -> R<usize> {
        let kind = match N {
            1 => "SCALAR",
            4 => "VEC4",
            _ => return Err("index width".into()),
        };
        let mut data = vec![];
        for row in rows {
            for x in row {
                data.extend(u16::try_from(x)?.to_le_bytes())
            }
        }
        check(!data.is_empty(), "empty indices")?;
        let view = self.view(&data);
        self.accessor(
            json!({"type":kind,"count":data.len()/(N*2),"componentType":5123,"bufferView":view}),
        )
    }
    fn accessor(&mut self, item: V) -> R<usize> {
        let rows = self.doc["accessors"].as_array_mut().unwrap();
        rows.push(item);
        Ok(rows.len() - 1)
    }
    pub fn finish(mut self) -> R<Vec<u8>> {
        self.doc["buffers"] = json!([{"byteLength":self.data.len()}]);
        Ok(l2_mesh::binary_glb(
            &serde_json::to_string(&self.doc)?,
            self.data,
            128 << 20,
        )?)
    }
}
#[test]
fn alignment_bounds_and_overflow() {
    let mut b = Binary::new();
    b.shorts([[1], [0], [2]]).unwrap();
    b.floats([[1., 2., 3.]], true).unwrap();
    assert_eq!(b.doc["bufferViews"][1]["byteOffset"], 8);
    assert_eq!(b.doc["accessors"][1]["min"], json!([1., 2., 3.]));
    assert!(b.shorts([[65536]]).is_err());
    assert!(b.floats([[f64::NAN]], false).is_err());
    let file = b.finish().unwrap();
    assert_eq!(
        file.len(),
        u32::from_le_bytes(file[8..12].try_into().unwrap()) as usize
    );
}
