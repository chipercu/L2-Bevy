/// Fan triangulation for previously validated ordered convex polygons.
pub fn convex_fan(n:usize)->Option<Vec<[u32;3]>>{
 if n<3 || n>u32::MAX as usize{return None;}
 Some((1..n as u32-1).map(|i|[0,i,i+1]).collect())
}
