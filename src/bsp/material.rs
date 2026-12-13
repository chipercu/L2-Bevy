use super::polygon::Surface;
/// Unnormalized source texture coordinates; texture dimensions and pan are external.
pub fn source_uv(s:&Surface,p:[f64;3])->Option<[f64;2]>{
 let d:[f64;3]=std::array::from_fn(|i|p[i]-s.base[i]);
 let uv=[(0..3).map(|i|d[i]*s.texture_u[i]).sum::<f64>(),(0..3).map(|i|d[i]*s.texture_v[i]).sum::<f64>()];
 uv.iter().all(|x|x.is_finite()).then_some(uv)
}
