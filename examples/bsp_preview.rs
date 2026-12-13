use bevy::prelude::*;
use l2_bevy::{bsp::{polygon::{Polygon,Surface},csg::{boolean,Operation},repair::subdivide_edges,mesh::render_buffers},bsp_render::to_bevy_mesh};
fn cuboid(lo:[f64;3],hi:[f64;3],id:i32)->Vec<Polygon>{
 let [x,y,z]=lo;let [a,b,c]=hi;
 let v=[[x,y,z],[a,y,z],[a,b,z],[x,b,z],[x,y,c],[a,y,c],[a,b,c],[x,b,c]];
 let faces=[([0,3,2,1],[0.,0.,-1.]),([4,5,6,7],[0.,0.,1.]),([0,1,5,4],[0.,-1.,0.]),([3,7,6,2],[0.,1.,0.]),([0,4,7,3],[-1.,0.,0.]),([1,2,6,5],[1.,0.,0.])];
 faces.into_iter().enumerate().map(|(i,(ids,normal))|Polygon{vertices:ids.map(|j|v[j]).to_vec(),surface:Surface{brush_ref:id,polygon_index:i as u32,material_ref:-id,flags:0,base:[0.;3],normal,texture_u:[1.,0.,0.],texture_v:[0.,1.,0.]}}).collect()
}
fn setup(mut commands:Commands,mut meshes:ResMut<Assets<Mesh>>,mut materials:ResMut<Assets<StandardMaterial>>){
 let wall=cuboid([-4.,0.,-0.5],[4.,4.,0.5],1);
 let door=cuboid([-1.,-1.,-1.],[1.,2.5,1.],2);
 let cut=boolean(wall,door,Operation::Subtract,1e-8,100000).expect("CSG wall");
 let repaired=subdivide_edges(&cut,100000).expect("repair");
 assert!(l2_bevy::bsp::csg::validate_closed_edges(&repaired,1e-8));
 for (id,b) in render_buffers(&repaired,1e-8).expect("buffers"){
 let color=if id == -1 {Color::srgb(0.65,0.68,0.72)}else{Color::srgb(0.85,0.48,0.2)};
 commands.spawn((Mesh3d(meshes.add(to_bevy_mesh(b,[1.,1.]).expect("mesh"))),MeshMaterial3d(materials.add(StandardMaterial{base_color:color,..default()}))));
 }
 commands.spawn((Camera3d::default(),Transform::from_xyz(8.,6.,12.).looking_at(Vec3::new(0.,2.,0.),Vec3::Y)));
 commands.spawn((DirectionalLight{illuminance:12000.,..default()},Transform::from_xyz(4.,8.,6.).looking_at(Vec3::ZERO,Vec3::Y)));
}
fn main(){App::new().add_plugins(DefaultPlugins).add_systems(Startup,setup).run();}
