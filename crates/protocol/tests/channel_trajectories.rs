use bevy_app::prelude::*;
use saladin_protocol::*;
use saladin_sim::*;
fn center(i:usize)->V2 {V2::new(Fx::from_num(i%384)+fx!("0.5"),Fx::from_num(i/384)+fx!("0.5"))}
fn app(seed: u64,kind:UnitKind,from:V2,reverse:bool)->App {
 let mut app=App::new();app.add_plugins(SimPlugin);app.finish();app.cleanup();app.world_mut().insert_resource(WorldConfig{seed});
 for id in if reverse {[2,1]}else{[1,2]} {
  app.world_mut().spawn((GameId(id),Owner(1),MatchId(1),Pos{pos:from,facing:ZERO},Unit::new(kind,from)));
 }
 step(app.world_mut());app
}
fn positions(app:&mut App)->Vec<(u64,V2)> {
 let mut q=app.world_mut().query::<(&GameId,&Pos,&Unit)>();let mut v:Vec<_>=q.iter(app.world()).map(|(id,p,_)|(id.0,p.pos)).collect();v.sort_by_key(|v|v.0);v
}
fn travel(seed: u64,from:V2,to:V2,kind:UnitKind,label:&str) {
 let dom=unit_def(kind).domain;let mut a=app(seed,kind,from,false);let mut b=app(seed,kind,from,true);
 for app in [&mut a,&mut b] {app.world_mut().resource_mut::<CommandQueue>().0.push(PlayerCommand::GroupMove{player_id:1,units:vec![1,2],target:to,formation:0});}
 let mut previous=positions(&mut a);
 for tick in 0..500 {
  step(a.world_mut());step(b.world_mut());
  assert_eq!(a.world().resource::<StateHash>().0,b.world().resource::<StateHash>().0,"{label} tick{tick}");
  let next=positions(&mut a);
  for ((id,old),(_,p)) in previous.iter().zip(&next) {
   assert!(domain_point_passable(seed,dom,*p),"{label} unit{id} point{p:?}");
   assert!(domain_segment_clear(seed,dom,*old,*p),"{label} unit{id} swept {old:?}->{p:?}");
  }
  previous=next;
 }
 for (id,p) in previous {assert!(dist(p,to)<fx!("2"),"{label} unit{id} stalled {p:?} -> {to:?}");}
}
#[test]
fn boats_follow_bends_confluences_and_lake_joins_without_crossing_banks() {
 let mut counts=[0;3];
 for (base,preset) in [(1,1),(4,0),(3,2)] {
  let seed=hydrology_seed(base,preset);let g=worldgrid::world_grid(seed);let f=g.channels().unwrap();
  let mut upstream=vec![vec![];384*384];for i in 0..f.flow.len(){if f.active[i]&&f.flow[i]>=0 {upstream[f.flow[i] as usize].push(i)}}
  for category in 0..3 {
   let found=(0..f.flow.len()).find_map(|i|{
    if g.biome[i]!=Biome::River||f.flow[i]<0 {return None}let j=f.flow[i] as usize;
    let bends=f.flow[j]>=0&&{let k=f.flow[j] as usize;let a=center(j).sub(center(i));let b=center(k).sub(center(j));a.x*b.y!=a.y*b.x};
    let matches=match category {0=>bends,1=>upstream[i].len()>1,_=>g.biome[j]==Biome::Lake};if !matches{return None}
    let mut a=i;for _ in 0..4 {if let Some(&p)=upstream[a].iter().max_by_key(|&&p|g.discharge[p]){a=p}else{break}}
    let mut b=j;for _ in 0..4 {if f.flow[b]>=0 {b=f.flow[b] as usize}else{break}}
    let (from,to)=(center(a),center(b));
    if !domain_point_passable(seed,Domain::Sea,from)||!domain_point_passable(seed,Domain::Sea,to)||water_region_at(seed,from.x,from.y)!=water_region_at(seed,to.x,to.y)||dist(from,to)<fx!("3"){return None}
    let mut astar=AStar::new();let path=astar.find_path_validated_in(&|x,y|is_sailable(seed,x,y),&|_,_|ONE,from.x,from.y,to.x,to.y,MAX_EXPANSIONS,Smoothing::Exact,&|a,b|domain_segment_clear(seed,Domain::Sea,a,b));
    (!path.is_empty()).then_some((from,to))
   });
   if let Some((from,to))=found {travel(seed,from,to,UnitKind::Barge,&format!("{base}/{preset}/feature{category}"));counts[category]+=1;}
  }
 }
 assert!(counts.iter().all(|&n|n>=1),"missing actual channel features {counts:?}");
}
#[test]
fn workers_cross_shallow_tributaries_and_stay_out_of_deep_channels() {
 let seed=hydrology_seed(1,1);let g=worldgrid::world_grid(seed);let mut exercised=0;
 for i in 0..g.biome.len() {
  if g.biome[i]!=Biome::Ford {continue}let p=center(i);let mut pair=None;
  for (dx,dy) in [(1,0),(0,1)] {
   let a=p.sub(V2::new(Fx::from_num(dx*3),Fx::from_num(dy*3)));let b=p.add(V2::new(Fx::from_num(dx*3),Fx::from_num(dy*3)));
   if domain_point_passable(seed,Domain::Land,a)&&domain_point_passable(seed,Domain::Land,b)&&domain_segment_clear(seed,Domain::Land,a,b){pair=Some((a,b));break}
  }
  if let Some((a,b))=pair {travel(seed,a,b,UnitKind::Peasant,"ford");exercised+=1;if exercised==3 {break}}
 }
 assert_eq!(exercised,3);
}

fn hydrology_seed(base: u64, preset: u8) -> u64 { (saladin_sim::compose_seed(base, preset) & u32::MAX as u64) | (3u64 << 32) }
