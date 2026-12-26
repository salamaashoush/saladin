use bevy::asset::RenderAssetUsages;
use bevy::light::EnvironmentMapLight;
use bevy::tasks::{AsyncComputeTaskPool, Task, block_on, poll_once};
use bevy::prelude::*;
use bevy::render::render_resource::{
    Extent3d, TextureDataOrder, TextureDimension, TextureFormat, TextureUsages, TextureViewDescriptor,
    TextureViewDimension,
};
use half::f16;

use super::light_rig::{LightRig, LightSetup, LightSystems};
use crate::camera::GameCamera;
use crate::render::core::palette::linear;

/// Mean colour of lit ground, bounced back up into walls and eaves.
const GROUND_BOUNCE: u32 = 0xA88E66;
const DIFFUSE_FACE: usize = 8;
const SPECULAR_FACE: usize = 32;
const LOBE_SAMPLES: usize = 192;

/// Seconds between two paintings of a sky that is slowly changing.
const REPAINT: f32 = 3.0;

#[derive(Component)]
struct SkyFill;

/// The sky the maps in use were painted from, and the one being painted.
#[derive(Default)]
struct Painting {
    shown: Option<LightRig>,
    at: f32,
    task: Option<(LightRig, Task<(Image, Image)>)>,
}

pub struct SkyFillPlugin;

impl Plugin for SkyFillPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(
            Update,
            // With or without land: a camera that gains a sky later has every
            // shader compiled a second time.
            light_from_sky.after(LightSystems),
        )
        .init_resource::<SkyPainted>();
    }
}

/// Whether the shade is lit by the sky of the light in use, or one near it.
#[derive(Resource, Default, PartialEq)]
pub struct SkyPainted(pub bool);

fn near(a: &LightRig, b: &LightRig) -> bool {
    a.direction.distance(b.direction) < 0.03 && (a.setup.fill / b.setup.fill - 1.0).abs() < 0.03
}

/// Radiance by direction, normalised so straight up has luminance one.
#[derive(Clone, Copy)]
struct SkyGradient {
    zenith: Vec3,
    horizon: Vec3,
    bounce: Vec3,
    toward_sun: Vec3,
    sun: Vec3,
}

const LUMA: Vec3 = Vec3::new(0.2126, 0.7152, 0.0722);

impl SkyGradient {
    fn new(setup: &LightSetup, direction: Vec3) -> Self {
        let zenith = linear(setup.zenith).truncate();
        let scale = 1.0 / zenith.dot(LUMA);
        let ground = linear(GROUND_BOUNCE).truncate();
        let sun = linear(setup.color).truncate();
        // Half the ground in view is taken to be in shadow.
        let lit = sun * (setup.direct_radiance() / setup.fill * 0.5) + zenith * scale;
        Self {
            zenith: zenith * scale,
            horizon: linear(setup.horizon).truncate() * scale,
            bounce: ground * lit * 0.55,
            toward_sun: Vec3::new(direction.x, 0.0, direction.z).normalize_or_zero(),
            sun,
        }
    }

    fn radiance(&self, d: Vec3) -> Vec3 {
        let up = d.y.max(0.0);
        let sky = self.horizon.lerp(self.zenith, up.powf(0.45));
        let warm = d.dot(self.toward_sun).max(0.0).powi(3) * (1.0 - up).powi(3);
        let sky = sky + self.sun * warm * 1.2;
        let below = (-d.y / 0.12 + 0.5).clamp(0.0, 1.0);
        sky.lerp(self.bounce, below)
    }

    /// Average over a lobe around `axis`; an exponent of one is the cosine
    /// lobe a Lambertian surface sees.
    fn gather(&self, axis: Vec3, exponent: f32) -> Vec3 {
        let turn = Quat::from_rotation_arc(Vec3::Z, axis);
        let mut total = Vec3::ZERO;
        for i in 0..LOBE_SAMPLES {
            let u = (i as f32 + 0.5) / LOBE_SAMPLES as f32;
            let cosine = u.powf(1.0 / (exponent + 1.0));
            let sine = (1.0 - cosine * cosine).max(0.0).sqrt();
            let angle = i as f32 * 2.399_963;
            total += self.radiance(turn * Vec3::new(angle.cos() * sine, angle.sin() * sine, cosine));
        }
        total / LOBE_SAMPLES as f32
    }
}

/// What a matt surface that faces up, sideways or down gets from the sky and
/// the ground, in cd/m2: the light the maps below give everything else.
pub(super) fn fill(setup: &LightSetup, direction: Vec3) -> [Vec3; 3] {
    let sky = SkyGradient::new(setup, direction);
    let up = sky.gather(Vec3::Y, 1.0);
    let across = Vec3::new(-direction.z, 0.0, direction.x).normalize_or(Vec3::X);
    [up, sky.gather(across, 1.0), sky.gather(Vec3::NEG_Y, 1.0)].map(|light| light * setup.fill / up.dot(LUMA))
}

/// World direction of a cube-map texel. Bevy flips z when it samples.
fn texel_direction(face: usize, x: usize, y: usize, size: usize) -> Vec3 {
    let u = (x as f32 + 0.5) / size as f32 * 2.0 - 1.0;
    let v = (y as f32 + 0.5) / size as f32 * 2.0 - 1.0;
    let d = match face {
        0 => Vec3::new(1.0, -v, -u),
        1 => Vec3::new(-1.0, -v, u),
        2 => Vec3::new(u, 1.0, v),
        3 => Vec3::new(u, -1.0, -v),
        4 => Vec3::new(u, -v, 1.0),
        _ => Vec3::new(-u, -v, -1.0),
    };
    (d * Vec3::new(1.0, 1.0, -1.0)).normalize()
}

fn cube(size: usize, mips: usize, value: impl Fn(usize, Vec3) -> Vec3) -> Image {
    let mut data = Vec::new();
    for face in 0..6 {
        for mip in 0..mips {
            let edge = (size >> mip).max(1);
            for y in 0..edge {
                for x in 0..edge {
                    let c = value(mip, texel_direction(face, x, y, edge));
                    data.extend([c.x, c.y, c.z, 1.0].into_iter().flat_map(|v| f16::from_f32(v).to_le_bytes()));
                }
            }
        }
    }
    let mut image = Image::new_uninit(
        Extent3d { width: size as u32, height: size as u32, depth_or_array_layers: 6 },
        TextureDimension::D2,
        TextureFormat::Rgba16Float,
        RenderAssetUsages::RENDER_WORLD,
    );
    image.texture_descriptor.mip_level_count = mips as u32;
    image.texture_descriptor.usage = TextureUsages::TEXTURE_BINDING | TextureUsages::COPY_DST;
    image.data_order = TextureDataOrder::LayerMajor;
    image.data = Some(data);
    image.texture_view_descriptor =
        Some(TextureViewDescriptor { dimension: Some(TextureViewDimension::Cube), ..default() });
    image
}

fn sky_maps(setup: &LightSetup, direction: Vec3) -> (Image, Image) {
    let sky = SkyGradient::new(setup, direction);
    // Straight up must receive exactly `fill`, which is what the contrast and
    // exposure are computed from.
    let level = 1.0 / sky.gather(Vec3::Y, 1.0).dot(LUMA);
    let diffuse = cube(DIFFUSE_FACE, 1, |_, d| sky.gather(d, 1.0) * level);
    let mips = SPECULAR_FACE.ilog2() as usize + 1;
    let specular = cube(SPECULAR_FACE, mips, |mip, d| {
        if mip == 0 {
            return sky.radiance(d) * level;
        }
        let roughness = (mip as f32 / (mips - 1) as f32).powi(2);
        sky.gather(d, (2.0 / (roughness * roughness) - 2.0).clamp(1.0, 4000.0)) * level
    });
    (diffuse, specular)
}

fn light_from_sky(
    mut commands: Commands,
    rig: Res<LightRig>,
    time: Res<Time<Real>>,
    mut images: ResMut<Assets<Image>>,
    mut painting: Local<Painting>,
    mut painted: ResMut<SkyPainted>,
    mut cameras: Query<(Entity, Option<&mut EnvironmentMapLight>, Has<SkyFill>), With<GameCamera>>,
) {
    let now = time.elapsed_secs();
    let mut finished = None;
    if let Some((_, task)) = &mut painting.task
        && let Some(maps) = block_on(poll_once(task))
    {
        finished = Some(maps);
        painting.shown = painting.task.take().map(|(rig, _)| rig);
    }
    for (entity, light, filled) in &mut cameras {
        if !filled {
            // Nothing lights the shade yet, so this once the frame waits.
            finished = Some(sky_maps(&rig.setup, rig.direction));
            painting.shown = Some(*rig);
            painting.at = now;
        }
        let Some(mut light) = light.filter(|_| filled) else {
            let (diffuse, specular) = finished.take().expect("painted above");
            commands.entity(entity).insert((
                SkyFill,
                EnvironmentMapLight {
                    diffuse_map: images.add(diffuse),
                    specular_map: images.add(specular),
                    intensity: rig.setup.fill,
                    ..default()
                },
                // The global default would add a second, uncoloured fill.
                AmbientLight { brightness: 0.0, ..default() },
            ));
            continue;
        };
        if let Some((diffuse, specular)) = finished.take() {
            // Painted over in place: a new texture reaches the card a frame
            // late, and for that frame every shadow would be black.
            for (map, painted) in [(&light.diffuse_map, diffuse), (&light.specular_map, specular)] {
                images.insert(map, painted).expect("the light holds its maps");
            }
        }
        if light.intensity != rig.setup.fill {
            light.intensity = rig.setup.fill;
        }
    }
    let stale = painting.shown.is_none_or(|shown| shown.setup != rig.setup || shown.direction != rig.direction);
    let fits = painting.shown.is_some_and(|shown| near(&shown, &rig));
    painted.set_if_neq(SkyPainted(fits));
    if stale && painting.task.is_none() && (!fits || now - painting.at > REPAINT) {
        let wanted = *rig;
        painting.at = now;
        painting.task =
            Some((wanted, AsyncComputeTaskPool::get().spawn(async move { sky_maps(&wanted.setup, wanted.direction) })));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::render::sky::light_rig::LightKey;

    #[test]
    fn level_ground_receives_exactly_the_fill_the_contrast_assumes() {
        for key in LightKey::ALL {
            let setup = key.setup();
            let sky = SkyGradient::new(&setup, setup.direction(1));
            let level = 1.0 / sky.gather(Vec3::Y, 1.0).dot(LUMA);
            let up = sky.gather(Vec3::Y, 1.0) * level;
            assert!((up.dot(LUMA) - 1.0).abs() < 1e-4);
            let sun = linear(setup.color);
            assert!(up.z / up.x > sun.z / sun.x, "{key:?}: shade on the ground must be cooler than the sun");
        }
    }

    #[test]
    fn walls_facing_the_sun_collect_warmer_sky_than_walls_facing_away() {
        let setup = LightKey::Golden.setup();
        let direction = setup.direction(1);
        let sky = SkyGradient::new(&setup, direction);
        let flat = Vec3::new(direction.x, 0.0, direction.z).normalize();
        let (toward, away) = (sky.gather(flat, 1.0), sky.gather(-flat, 1.0));
        assert!(toward.x / toward.z > away.x / away.z * 1.05, "{toward} vs {away}");
        let below = sky.gather(Vec3::NEG_Y, 1.0);
        assert!(below.x > below.z, "bounced light carries the ground's colour");
    }

    #[test]
    fn cube_faces_cover_every_direction_once() {
        let axes = [Vec3::X, Vec3::NEG_X, Vec3::Y, Vec3::NEG_Y, Vec3::NEG_Z, Vec3::Z];
        for (face, axis) in axes.into_iter().enumerate() {
            let center = (texel_direction(face, 3, 3, 8) + texel_direction(face, 4, 4, 8)).normalize();
            assert!(center.dot(axis) > 0.999, "face {face} looks toward {center}");
        }
    }

    #[test]
    fn a_new_sky_is_painted_over_the_old_one() {
        use bevy::time::TimeUpdateStrategy;
        AsyncComputeTaskPool::get_or_init(bevy::tasks::TaskPool::new);
        let mut app = App::new();
        app.add_plugins((bevy::time::TimePlugin, bevy::asset::AssetPlugin::default())).init_asset::<Image>();
        app.insert_resource(TimeUpdateStrategy::ManualDuration(std::time::Duration::from_secs(4)));
        app.insert_resource(LightRig::new(LightKey::Day, 0));
        app.init_resource::<SkyPainted>().add_systems(Update, light_from_sky);
        let camera = app.world_mut().spawn(GameCamera).id();
        app.update();
        let maps = |app: &App| {
            let light = app.world().get::<EnvironmentMapLight>(camera).expect("lit from the first frame");
            (light.diffuse_map.id(), light.specular_map.id())
        };
        let first = maps(&app);
        let noon = app.world().resource::<Assets<Image>>().get(first.0).unwrap().data.clone();
        app.world_mut().resource_mut::<LightRig>().setup = LightKey::Night.setup();
        let repainted = |app: &App| app.world().resource::<Assets<Image>>().get(first.0).unwrap().data != noon;
        for _ in 0..2000 {
            app.update();
            assert_eq!(maps(&app), first, "a fresh texture is a frame without any light from the sky");
            if repainted(&app) {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
        panic!("the night was never painted");
    }

    #[test]
    fn maps_hold_every_mip_of_every_face() {
        let setup = LightKey::Day.setup();
        let (diffuse, specular) = sky_maps(&setup, setup.direction(0));
        assert_eq!(diffuse.data.unwrap().len(), DIFFUSE_FACE * DIFFUSE_FACE * 6 * 8);
        let texels: usize = (0..6).map(|mip| (SPECULAR_FACE >> mip).pow(2)).sum();
        assert_eq!(specular.data.unwrap().len(), texels * 6 * 8);
    }
}
