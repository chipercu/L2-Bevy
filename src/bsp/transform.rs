use super::vertex::Vertex;
/// Explicit affine transform; legacy Unreal brush composition is not assumed.
pub struct Affine { pub linear:[[f64;3];3], pub translation:Vertex }
impl Affine {
 pub fn point(&self,p:Vertex)->Option<Vertex>{
 let v=std::array::from_fn(|i|self.translation[i]+(0..3).map(|j|self.linear[i][j]*p[j]).sum::<f64>());
 v.iter().all(|x|x.is_finite()).then_some(v)
 }
}
