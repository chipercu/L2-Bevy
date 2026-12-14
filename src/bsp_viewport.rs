//! Opt-in derived BSP asset layer in the terrain viewport.
use bevy::{asset::{AssetLoader,LoadContext,LoadState,io::Reader},prelude::*};
use l2_bevy::{bsp::edit::RebuiltMeshes,bsp_render::RebuiltBspScene};
#[derive(Asset,TypePath)]
struct BspMeshAsset(RebuiltMeshes);
#[derive(Default,TypePath)]
struct BspMeshLoader;
impl AssetLoader for BspMeshLoader{
 type Asset=BspMeshAsset;type Settings=();type Error=std::io::Error;
 async fn load(&self,reader:&mut dyn Reader,_:&(),_:&mut LoadContext<'_>)->Result<BspMeshAsset,Self::Error>{
 let mut bytes=Vec::new();reader.read_to_end(&mut bytes).await?;
 l2_bevy::bsp::mesh_wire::decode(&bytes).map(BspMeshAsset).map_err(|e|std::io::Error::new(std::io::ErrorKind::InvalidData,e))
 }
 fn extensions(&self)->&[&str]{&["bsm1"]}
}
#[derive(Resource,Default)]
struct Layer{scene:RebuiltBspScene,pending:Option<Handle<BspMeshAsset>>,revision:u64,status:String}
pub struct BspViewportPlugin;
impl Plugin for BspViewportPlugin{
 fn build(&self,app:&mut App){
 app.init_asset::<BspMeshAsset>().init_asset_loader::<BspMeshLoader>().init_resource::<Layer>().add_systems(Update,update);
 }
}
fn update(keys:Res<ButtonInput<KeyCode>>,server:Res<AssetServer>,assets:Res<Assets<BspMeshAsset>>,mut layer:ResMut<Layer>,mut commands:Commands,mut meshes:ResMut<Assets<Mesh>>,mut materials:ResMut<Assets<StandardMaterial>>){
 if keys.just_pressed(KeyCode::F11){
 if layer.pending.is_some()||layer.scene.revision().is_some(){
 layer.pending=None;layer.scene.clear(&mut commands,&mut meshes,&mut materials);layer.status="disabled".into();
 }else{
 layer.pending=Some(server.load("world/bsp/preview.bsm1"));layer.status="loading".into();
 }
 }
 if let Some(handle)=layer.pending.clone(){
 if let Some(asset)=assets.get(&handle){
 if let Some(revision)=layer.revision.checked_add(1){
 match layer.scene.apply(revision,&asset.0,&mut commands,&mut meshes,&mut materials){
 Ok(_)=>{layer.revision=revision;layer.status="loaded".into();},
 Err(e)=>layer.status=format!("render error: {e}")
 }
 }
 layer.pending=None;
 }else if let Some(LoadState::Failed(e))=server.get_load_state(handle.id()){
 layer.status=format!("load error: {e}");layer.pending=None;
 }
 }
 if layer.is_changed(){super::editor::publish("bsp",&layer.status);}
}
