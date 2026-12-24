use saladin_sim::*;
use saladin_sim::{pathfinding::*};
#[test]
fn a_validated_route_never_visits_an_unsearched_start_tile_center() {
 let from=V2::new(fx!("10.8"),fx!("10.8"));let to=V2::new(fx!("11.5"),fx!("11.5"));
 let obstacle=V2::new(fx!("10.6"),fx!("10.6"));
 let clear=|a:V2,b:V2|{let d=b.sub(a);let v=obstacle.sub(a);let t=if d.len2()>ZERO {((v.x*d.x+v.y*d.y)/d.len2()).clamp(ZERO,ONE)}else{ZERO};dist2(a.add(d.scale(t)),obstacle)>fx!("0.0144")};
 let pass=|x,y|matches!((x,y),(10,10)|(11,10)|(11,11));let cost=|x,_|if x==11{Fx::from_num(100)}else{ONE};
 let path=AStar::new().find_path_validated_in(&pass,&cost,from.x,from.y,to.x,to.y,MAX_EXPANSIONS,Smoothing::Exact,&clear);
 assert!(!path.is_empty());assert_eq!(path.last(),Some(&to));let mut previous=from;
 for next in path {assert!(clear(previous,next),"invalid reconstructed leg {previous:?} -> {next:?}");previous=next;}
}

#[test]
fn endpoints_in_one_tile_still_route_around_a_bilinear_bank() {
 let from=V2::new(fx!("10.61"),fx!("10.69"));let to=V2::new(fx!("10.69"),fx!("10.61"));
 let value=|p:V2| ONE-fx!("46")*(p.x-fx!("10.5")).max(ZERO)*(p.y-fx!("10.5")).max(ZERO);
 let clear=|a:V2,b:V2| (0..=128).all(|i|value(a.add(b.sub(a).scale(Fx::from_num(i)/fx!("128"))))>ZERO);
 assert!(clear(from,from)&&clear(to,to));assert!(!clear(from,to));
 let pass=|x,y|matches!((x,y),(10,10)|(11,10)|(10,11));
 let path=AStar::new().find_path_validated_in(&pass,&|_,_|ONE,from.x,from.y,to.x,to.y,MAX_EXPANSIONS,Smoothing::Exact,&clear);
 assert!(!path.is_empty());assert_eq!(path.last(),Some(&to));let mut previous=from;
 for next in path {assert!(clear(previous,next));previous=next;}
}

#[test]
fn a_subpixel_axis_delta_still_visits_the_crossed_tile() {
 for epsilon in [Fx::from_bits(1),fx!("0.000001")] {
  let from=V2::new(Fx::from_num(10)+epsilon,fx!("10.2"));
  let to=V2::new(Fx::from_num(10)-epsilon,fx!("10.8"));
  assert!(clear_straight_line(&|x,y|y==10&&(x==9||x==10),from,to));
  assert!(!clear_straight_line(&|x,y|y==10&&x==10,from,to));
 }
}
