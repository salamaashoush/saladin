import package::render::shaders::lib::{
    blend::apply_planar_normal,
    material::{cover_a_at, cover_b_at, frame, relief_at, site_at, stamps_at, water_at},
    noise::{hash21, value_noise},
    palette::{luminance, lush, rock, snow, wetten},
};
import super::tone::{country, crowd_at, land_at, sheep_track, wades};

@group(constants::MATERIAL_BIND_GROUP) @binding(112) var albedo_height: texture_2d_array<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(113) var normal_rough_ao: texture_2d_array<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(114) var layer_sampler: sampler;
struct LayerFacts {
    // mean linear colour, mean height
    means: array<vec4<f32>, 12>,
    // depth of the relief as a share of the tile's width, and the power that
    // turns a stored height into a true one
    relief: array<vec4<f32>, 12>,
}
@group(constants::MATERIAL_BIND_GROUP) @binding(115) var<uniform> layers: LayerFacts;

const LUSH: i32 = 0;
const DRY: i32 = 1;
const LITTER: i32 = 2;
const SOIL: i32 = 3;
const FURROWS: i32 = 4;
const SAND: i32 = 5;
const GRAVEL: i32 = 6;
const COBBLES: i32 = 7;
const CRACKED: i32 = 8;
const STRATA: i32 = 9;
const BROKEN: i32 = 10;
const SNOW: i32 = 11;
const LAYERS: i32 = 12;

// World units one tile of each layer's art covers.
const SPAN: array<f32, 12> = array<f32, 12>(3.6, 3.8, 4.0, 2.2, 5.0, 5.5, 2.8, 2.3, 2.7, 7.0, 9.0, 9.0);
// How far a layer's own relief reaches into its neighbour, in tile heights.
const BLEND: f32 = 0.13;

// Height of rock one tile of the strata art covers.
const STRATUM: f32 = 5.9;

struct Ground {
    albedo: vec3<f32>,
    normal: vec3<f32>,
    roughness: f32,
    occlusion: f32,
}

struct Sample {
    albedo: vec3<f32>,
    height: f32,
    // surface gradient along the two axes the uv runs in
    slope: vec2<f32>,
    roughness: f32,
    occlusion: f32,
}

struct Planar {
    at: vec2<f32>,
    ddx: vec2<f32>,
    ddy: vec2<f32>,
}

struct Footing {
    uv: vec2<f32>,
    ddx: vec2<f32>,
    ddy: vec2<f32>,
}

fn read_layer(layer: i32, f: Footing) -> Sample {
    let color = textureSampleGrad(albedo_height, layer_sampler, f.uv, layer, f.ddx, f.ddy);
    let detail = textureSampleGrad(normal_rough_ao, layer_sampler, f.uv, layer, f.ddx, f.ddy);
    let n = detail.xy * 2.0 - 1.0;
    let up = sqrt(max(1.0 - dot(n, n), 0.04));
    // Baked normals point y up the image, where v runs down it.
    return Sample(color.rgb, color.a, vec2<f32>(-n.x, n.y) / up, detail.z, detail.w);
}

fn footing(p: Planar, layer: i32) -> Footing {
    var spans = SPAN;
    let span = spans[layer];
    return Footing(p.at / span, p.ddx / span, p.ddy / span);
}

// The layer laid down at another angle and size. `angle` is its cosine and sine.
fn read_turned(layer: i32, f: Footing, angle: vec2<f32>, scale: f32) -> Sample {
    let turn = mat2x2<f32>(angle.x, angle.y, -angle.y, angle.x);
    var found = read_layer(layer, Footing(turn * f.uv * scale, turn * f.ddx * scale, turn * f.ddy * scale));
    found.slope = found.slope * turn;
    return found;
}

// Which way the art of a layer runs on the ground, as a cosine and sine, and
// the ground it is spread on.
struct Lie {
    plane: Planar,
    along: vec2<f32>,
}

// Furrows run the way their field was ploughed. Beds of rock share one strike
// across the country and bend with it.
fn lie_of(layer: i32, plane: Planar, beds: Lie, plough: vec2<f32>) -> Lie {
    if layer == FURROWS { return Lie(plane, plough); }
    if layer == STRATA { return beds; }
    return Lie(plane, vec2<f32>(1.0, 0.0));
}

fn read_laid(layer: i32, lie: Lie) -> Sample {
    let f = footing(lie.plane, layer);
    if layer == FURROWS || layer == STRATA { return read_turned(layer, f, vec2<f32>(lie.along.x, -lie.along.y), 1.0); }
    return read_layer(layer, f);
}

// Tilted beds cut off by the surface: their edges follow the strike on level
// ground and swing round with the contours on a slope.
fn beds_at(world: vec3<f32>, ddx: vec3<f32>, ddy: vec3<f32>) -> Lie {
    let along = normalize(vec2<f32>(frame.wind.x * 0.80 - frame.wind.y * 0.60, frame.wind.x * 0.60 + frame.wind.y * 0.80));
    let dip = vec2<f32>(-along.y, along.x);
    let p = world.xz;
    let bend = (value_noise(p * 0.045 + 27.0) - 0.5) * 4.5 + (value_noise(p * 0.21 + 81.0) - 0.5) * 1.7 + world.y * 0.9;
    return Lie(Planar(p + dip * bend, ddx.xz + dip * ddx.y * 0.9, ddy.xz + dip * ddy.y * 0.9), along);
}

// The same beds from another stretch of the art, so that no ledge comes round
// twice, with each bed keeping its own shade.
fn read_beds(beds: Lie) -> Sample {
    var found = read_laid(STRATA, beds);
    var spans = SPAN;
    let at = vec2<f32>(dot(beds.plane.at, beds.along), dot(beds.plane.at, vec2<f32>(-beds.along.y, beds.along.x))) / spans[STRATA];
    let shifted = Lie(Planar(beds.plane.at + beds.along * spans[STRATA] * 0.43, beds.plane.ddx, beds.plane.ddy), beds.along);
    let other = read_laid(STRATA, shifted);
    let turn = smoothstep(0.44, 0.56, value_noise(vec2<f32>(at.x * 1.3, at.y * 0.5) + 19.0));
    found = Sample(mix(found.albedo, other.albedo, turn), mix(found.height, other.height, turn), mix(found.slope, other.slope, turn),
        mix(found.roughness, other.roughness, turn), mix(found.occlusion, other.occlusion, turn));
    found.albedo *= 0.86 + 0.28 * value_noise(vec2<f32>(at.x * 0.8, at.y * 6.0) + 51.0);
    return found;
}

fn soil_survey(albedo: vec3<f32>, fertility: f32, land: f32) -> vec3<f32> {
    let barren = vec3<f32>(0.32, 0.06, 0.05);
    let fair = vec3<f32>(0.35, 0.30, 0.05);
    let rich = vec3<f32>(0.06, 0.42, 0.10);
    var tint = mix(barren, fair, smoothstep(0.10, 0.30, fertility));
    tint = mix(tint, rich, smoothstep(0.30, 0.62, fertility));
    // Steps let the eye count quality instead of guessing at a wash.
    let band = 0.85 + 0.15 * step(0.5, fract(fertility * 8.0));
    return mix(albedo, tint * band, frame.overlay.x * land * 0.7);
}

// Light gathered into moving lines on a shallow bed.
fn caustics(world: vec2<f32>) -> f32 {
    let t = frame.time.x;
    let a = value_noise(world * 1.7 + vec2<f32>(t * 0.21, t * 0.17));
    let b = value_noise(world * 2.1 + vec2<f32>(-t * 0.19, t * 0.23) + 7.7);
    let line = 1.0 - abs(a - b) * 3.2;
    return pow(clamp(line, 0.0, 1.0), 5.0);
}

// `uphill` is the smooth normal of the terrain mesh. `ddx` and `ddy` are the
// screen derivatives of `world`, taken by the caller outside any branch.
fn evaluate_ground(world: vec3<f32>, uphill: vec3<f32>, ddx: vec3<f32>, ddy: vec3<f32>) -> Ground {
    let p = world.xz;
    let footprint = max(length(ddx.xz), length(ddy.xz));
    let ragged = vec2<f32>(value_noise(p * 0.9), value_noise(p * 0.9 + 31.7)) - 0.5;
    let frayed = vec2<f32>(value_noise(p * 2.7 + 5.1), value_noise(p * 2.7 + 71.3)) - 0.5;
    let q = p + ragged * 1.1 + frayed * 0.5;

    let a = cover_a_at(q);
    let b = cover_b_at(q);
    let land = land_at(q);
    let tone = country(q);
    let relief = relief_at(p);
    let water = water_at(p);
    let marks = stamps_at(p + frayed * 0.25);
    let site = site_at(p);
    let plough = vec2<f32>(cos(site.furrow), sin(site.furrow));
    let beds = beds_at(world, ddx, ddy);

    let steep = sqrt(max(1.0 - uphill.y * uphill.y, 0.0)) / max(uphill.y, 0.05);
    let grit = value_noise(p * 0.55 + 9.0) * 0.6 + value_noise(p * 2.3) * 0.4 - 0.5;
    // Worked ground that falls away where the land as it was made does not has
    // been dug: a steep side of a ditch is cut earth, never living rock.
    let lie = relief.normal.xz / max(relief.normal.y, 0.05) - uphill.xz / max(uphill.y, 0.05);
    let dug = smoothstep(0.10, 0.30, length(lie)) * smoothstep(0.12, 0.34, marks.apron);
    let crag = smoothstep(0.42, 0.60, steep + grit * 0.22) * (1.0 - dug);
    let slipping = smoothstep(0.26, 0.42, steep + grit * 0.18) * (1.0 - crag) * (1.0 - dug);

    // Snow thins on steep and sunward ground and gathers in the hollows.
    let sunward = dot(normalize(uphill.xz + vec2<f32>(0.0001)), frame.sun_direction.xz) * min(steep, 1.0);
    var white = b.w * 1.15 + (-smoothstep(0.35, 0.9, steep) * 0.75 - sunward * 0.45 + (1.0 - relief.open) * 0.5 + grit * 0.45) * smoothstep(0.02, 0.35, b.w);
    white *= frame.weather.z;

    // Turf stops short of running water at a strip of mud and stones.
    let margin = smoothstep(0.35, 0.65, land.fresh) * (1.0 - smoothstep(0.02, 0.50, water.shore + grit * 0.6))
        // In places the turf hangs right over the water.
        * smoothstep(0.30, 0.52, value_noise(p * 0.33 + 12.0));

    var weight: array<f32, 12>;
    let turf_wear = 1.0 - slipping * 0.65;
    weight[LUSH] = a.x * turf_wear;
    weight[DRY] = a.y * turf_wear;
    let litter = a.z * land.litter;
    let furrows = (a.z - litter) * tone.furrows;
    weight[LITTER] = litter;
    weight[FURROWS] = furrows * 1.15;
    weight[SOIL] = a.z - litter - furrows + b.y;
    weight[SAND] = a.w;
    let shed = max(a.x + a.y, 0.35) * slipping * 0.65;
    // Hard beds stand out of the hillside in ribs. The soft ones between them
    // have crumbled, and gravel, earth and thin grass fill the troughs.
    let strike = beds.along;
    let across_beds = dot(beds.plane.at, vec2<f32>(-strike.y, strike.x));
    let rib = value_noise(vec2<f32>(dot(beds.plane.at, strike) * 0.13, across_beds * 0.62) + 5.7);
    let outcrop = land.rock * smoothstep(0.42, 0.54, rib * 0.58 + value_noise(p * 0.17 + 40.0) * 0.30 + value_noise(p * 1.1) * 0.12);
    let rubble_field = smoothstep(0.38, 0.62, value_noise(p * 0.24 + 88.0) * 0.7 + value_noise(p * 1.3 + 4.0) * 0.3);
    let loose = b.x * (1.0 - outcrop);
    let tufted = smoothstep(0.46, 0.62, value_noise(p * 0.31 + 14.0) * 0.6 + value_noise(p * 1.7 + 3.0) * 0.4) * land.rock * (1.0 - smoothstep(0.02, 0.3, b.w));
    weight[STRATA] = b.x * outcrop * 0.95 + shed * 0.35;
    weight[GRAVEL] = loose * mix(0.35, 1.0, rubble_field) * (1.0 - tufted) + shed * 0.65;
    weight[SOIL] += loose * mix(0.65, 0.0, rubble_field) * (1.0 - tufted);
    weight[DRY] += loose * tufted;
    weight[BROKEN] = 0.0;
    weight[COBBLES] = 0.0;
    weight[CRACKED] = b.z;
    // Mud splits where the last rain stood and nothing has drunk since: in
    // level hollows far from any water.
    let hollow = smoothstep(0.99, 0.93, relief.open) * (1.0 - smoothstep(0.05, 0.14, steep)) * smoothstep(9.0, 16.0, water.shore);
    let parched = (a.z - litter - furrows) * (1.0 - tone.furrows) * hollow
        * smoothstep(0.56, 0.68, value_noise(p * 0.21 + 33.0) * 0.75 + value_noise(p * 0.9) * 0.25) * 0.8;
    let gritty = (weight[SOIL] - parched) * smoothstep(0.52, 0.70, value_noise(p * 0.27 + 47.0) * 0.6 + value_noise(p * 1.1 + 8.0) * 0.4) * (1.0 - tone.furrows) * 0.55;
    weight[SOIL] -= parched + gritty;
    weight[GRAVEL] += gritty;
    weight[CRACKED] += parched;
    weight[SNOW] = 0.0;

    // What the frost breaks off a cliff lies at its foot, coarse against the
    // wall and thinning out into the grass. Along the brim wind keeps the soil
    // thin.
    let scree = smoothstep(0.12, 0.70, -site.verge + grit * 0.55) * (1.0 - crag);
    let brim = smoothstep(0.55, 0.95, site.verge + grit * 0.5) * (1.0 - crag);
    let thinned = max(scree * 0.92, brim * 0.45);
    for (var i = 0; i < LAYERS; i += 1) { weight[i] *= 1.0 - thinned; }
    let coarse = smoothstep(0.45, 0.85, -site.verge + frayed.y * 0.5);
    weight[STRATA] += scree * coarse * 0.35 + brim * 0.25;
    weight[GRAVEL] += scree * (0.92 - coarse * 0.25) + brim * 0.25;

    for (var i = 0; i < LAYERS; i += 1) { weight[i] *= 1.0 - margin; }
    let stony = smoothstep(0.40, 0.60, value_noise(p * 0.37 + 60.0));
    weight[GRAVEL] += margin * mix(0.35, 1.0, stony);
    weight[SOIL] += margin * mix(0.65, 0.0, stony);

    // Feet strip the turf to earth. Roads are the same earth, paved in patches
    // where the traffic runs.
    let verge = land.road + grit * 0.7 + frayed.x * 0.5;
    let road = smoothstep(-0.28, 0.22, verge) * (1.0 - crag);
    let turf = clamp(weight[LUSH] + weight[DRY], 0.0, 1.0);
    var trail = 0.0;
    if turf > 0.3 && frame.time.w < 70.0 { trail = sheep_track(p + ragged * 0.35) * smoothstep(0.3, 0.7, turf) * (1.0 - smoothstep(50.0, 70.0, frame.time.w)); }
    // Half the mark is ground kept bare by work, the whole of it a laid road.
    let bare = min(marks.apron * 2.0, 1.0);
    let laid_road = smoothstep(0.62, 0.86, marks.apron);
    let tread = max(max(road, trail * 0.62), max(smoothstep(0.10, 0.55, marks.wear), smoothstep(0.15, 0.6, bare)));
    let earth = max(tread, dug);
    for (var i = 0; i < LAYERS; i += 1) { weight[i] *= 1.0 - earth; }
    let paved = max(
        road * smoothstep(0.15, 0.55, verge + grit * 0.6),
        smoothstep(0.35, 0.8, bare * 0.6 + marks.wear * 0.7 + grit * 0.3),
    );
    // Where the way comes down to fresh water the earth is washed off it and
    // clean gravel lies across the bed and up both banks.
    let washed = smoothstep(-1.7, -0.6, land.road + grit * 0.5) * (1.0 - smoothstep(0.7, 2.3, water.shore + grit * 0.9)) * wades(p, water.flow);
    let ford = max(washed, smoothstep(0.30, 0.70, land.ford + grit * 0.5)) * smoothstep(0.35, 0.65, land.fresh) * (1.0 - crag);
    let stones = max(paved * 0.5, laid_road * (0.90 - 0.25 * smoothstep(0.62, 0.80, value_noise(p * 0.9 + 21.0)))) * (1.0 - dug);
    weight[SOIL] += earth * (1.0 - stones);
    weight[COBBLES] += earth * stones;
    for (var i = 0; i < LAYERS; i += 1) { weight[i] *= 1.0 - ford; }
    weight[GRAVEL] += ford * 0.65;
    weight[COBBLES] += ford * 0.35;

    // The three strongest layers carry the pixel.
    var best = vec3<i32>(0);
    var share = vec3<f32>(-1.0);
    for (var i = 0; i < LAYERS; i += 1) {
        let w = weight[i];
        if w > share.x { best = vec3<i32>(i, best.xy); share = vec3<f32>(w, share.xy); }
        else if w > share.y { best = vec3<i32>(best.x, i, best.y); share = vec3<f32>(share.x, w, share.y); }
        else if w > share.z { best.z = i; share.z = w; }
    }

    let plane = Planar(p, ddx.xz, ddy.xz);
    let laid = lie_of(best.x, plane, beds, plough);
    let first = read_laid(best.x, laid);
    // A second look at the leading layer, turned and enlarged, breaks the beat
    // the tile would drum across a wide view.
    let again = read_turned(best.x, footing(plane, best.x), vec2<f32>(0.7986, 0.6018), select(0.41, 0.77, best.x == SOIL));
    let twin = smoothstep(0.35, 0.65, value_noise(p * 0.11 + 3.3)) * max(step(f32(best.x), 3.5), step(7.5, f32(best.x)) * step(f32(best.x), 8.5));
    var lead = first;
    lead.albedo = mix(first.albedo, again.albedo, twin * 0.65);
    lead.height = mix(first.height, again.height, twin * 0.5);
    lead.slope = mix(first.slope, again.slope, twin * 0.6);
    if best.x == STRATA { lead = read_beds(beds); }
    if best.x == SOIL {
        // Its clods are plates with clean edges, which a wide view turns into
        // paving. Dust and crumbs lie over most of them.
        let dust = 0.90 + value_noise(p * 0.8 + 3.0) * 0.08 + value_noise(p * 3.7) * 0.07 + value_noise(p * 11.0) * 0.07 * (1.0 - smoothstep(0.03, 0.12, footprint));
        lead.albedo = mix(lead.albedo, layers.means[SOIL].rgb * dust, 0.72);
        lead.slope *= 0.40;
        lead.occlusion = mix(lead.occlusion, 1.0, 0.6);
    }
    if best.x == CRACKED {
        // The splits are hairlines in the mud, not joints between slabs.
        lead.albedo = mix(lead.albedo, layers.means[CRACKED].rgb * (0.95 + grit * 0.16), 0.55);
        lead.slope *= 0.35;
    }
    if best.x == SAND {
        // The sea combs its own beach flat; only dry sand keeps the wind's ripples.
        let combed = mix(0.85, 0.45, smoothstep(4.0, 9.0, water.shore));
        lead.albedo = mix(lead.albedo, layers.means[SAND].rgb * (0.93 + grit * 0.12), combed);
        lead.slope *= 1.0 - combed;
        lead.occlusion = mix(lead.occlusion, 1.0, combed);
        lead.height = mix(lead.height, 0.48, combed);
    }
    var second = first;
    var third = first;
    if share.y > 0.02 { second = read_laid(best.y, lie_of(best.y, plane, beds, plough)); }
    if share.z > 0.05 { third = read_laid(best.z, lie_of(best.z, plane, beds, plough)); }

    let raised = max(share, vec3<f32>(0.0)) + vec3<f32>(lead.height, second.height, third.height) * 0.55 * step(vec3<f32>(0.02), share);
    var mixed = max(raised - (max(raised.x, max(raised.y, raised.z)) - BLEND), vec3<f32>(0.0));
    mixed /= mixed.x + mixed.y + mixed.z;

    var albedo = lead.albedo * mixed.x + second.albedo * mixed.y + third.albedo * mixed.z;
    var height = lead.height * mixed.x + second.height * mixed.y + third.height * mixed.z;
    let slope = lead.slope * mixed.x + second.slope * mixed.y + third.slope * mixed.z;
    var roughness = lead.roughness * mixed.x + second.roughness * mixed.y + third.roughness * mixed.z;
    var occlusion = lead.occlusion * mixed.x + second.occlusion * mixed.y + third.occlusion * mixed.z;
    let mean = layers.means[best.x].rgb * mixed.x + layers.means[best.y].rgb * mixed.y + layers.means[best.z].rgb * mixed.z;

    // Close by the art keeps its own hues; from afar the country's colours lead.
    let distance = smoothstep(16.0, 70.0, frame.time.w);
    var goal = mix(tone.color, vec3<f32>(0.40, 0.29, 0.175) * (1.0 + grit * 0.25), earth * 0.8);
    goal = mix(goal, mix(vec3<f32>(0.23, 0.17, 0.105), vec3<f32>(0.36, 0.32, 0.25), stony), margin * 0.85);
    goal = mix(goal, vec3<f32>(0.43, 0.365, 0.27) * (1.0 + grit * 0.4), ford * 0.85);
    let talus = mix(rock(frame), tone.color, 0.50) * (1.12 + grit * 0.25);
    goal = mix(goal, talus, max(scree * 0.85, brim * 0.40));
    let pull = mix(0.62, 0.86, distance);
    // From high up the tufts and clods of the art are only an even stipple.
    let high = smoothstep(16.0, 40.0, frame.time.w);
    let tufts = clamp(weight[LUSH] + weight[DRY] + weight[LITTER], 0.0, 1.0);
    // Fallen leaves are the busiest thing on the ground, so they calm down
    // before anything else does.
    let quiet = max(high * mix(0.6, 0.9, tufts), clamp(weight[LITTER], 0.0, 1.0) * smoothstep(7.0, 15.0, frame.time.w) * 0.6);
    albedo = mix(albedo, mean, quiet);
    albedo = mix(albedo, albedo / max(mean, vec3<f32>(0.03)) * goal, pull);

    // Detail finer than a couple of pixels only shimmers.
    let relief_keep = 1.0 - smoothstep(0.10, 0.45, footprint);
    var normal = normalize(uphill - (vec3<f32>(slope.x, 0.0, slope.y)
        - uphill * dot(vec3<f32>(slope.x, 0.0, slope.y), uphill)) * mix(0.35, 1.0, relief_keep) * (1.0 - quiet * 0.8));

    if crag > 0.0 {
        // Beds of stone run level through the hill, whichever way it faces.
        let sway = (value_noise(p * 0.09) - 0.5) * 1.6 + (value_noise(p * 0.45) - 0.5) * 0.35;
        let axis = abs(uphill.xz);
        let across = smoothstep(-0.12, 0.12, axis.x - axis.y + grit * 0.1);
        // Beds differ in thickness and lie at a slight tilt.
        let thick = value_noise(vec2<f32>(world.y * 0.55, 4.7)) * 1.5 + value_noise(vec2<f32>(world.y * 1.7, 9.1)) * 0.5;
        let level = (world.y + sway + thick + dot(p, vec2<f32>(0.035, 0.022))) / STRATUM;
        let span = 1.0 / 8.0;
        let along_x = Footing(vec2<f32>(p.x * span, -level), vec2<f32>(ddx.x * span, -ddx.y / STRATUM),
            vec2<f32>(ddy.x * span, -ddy.y / STRATUM));
        let along_z = Footing(vec2<f32>(p.y * span + 0.37, -level), vec2<f32>(ddx.z * span, -ddx.y / STRATUM),
            vec2<f32>(ddy.z * span, -ddy.y / STRATUM));
        var side = along_x;
        if across > 0.5 { side = along_z; }
        // Another stretch of the same beds takes turns with the first along the
        // wall, level with it, so no ledge comes round twice.
        var face = read_layer(STRATA, side);
        let stretch = smoothstep(0.42, 0.58, value_noise(vec2<f32>(select(p.x, p.y, across > 0.5) * 0.17 + 40.0, world.y * 0.1)));
        let other = read_layer(STRATA, Footing(side.uv * vec2<f32>(0.73, 1.0) + vec2<f32>(0.43, 0.375), side.ddx, side.ddy));
        face = Sample(mix(face.albedo, other.albedo, stretch), mix(face.height, other.height, stretch), mix(face.slope, other.slope, stretch),
            mix(face.roughness, other.roughness, stretch), mix(face.occlusion, other.occlusion, stretch));
        let rubble = read_beds(beds);
        let shelf = smoothstep(0.62, 0.86, uphill.y + (face.height - 0.5) * 0.25);
        // Joints split the beds from top to bottom, and whole panels of the
        // face are plain where a slab came away.
        let run = select(p.x, p.y, across > 0.5);
        let joint = value_noise(vec2<f32>(run * 1.15 + sway, world.y * 0.16));
        let crack = (1.0 - smoothstep(0.02, 0.09, abs(joint - 0.5))) * relief_keep;
        let bare = smoothstep(0.45, 0.70, value_noise(vec2<f32>(run * 0.27 + 7.0, world.y * 0.22 + sway)));
        var stone = mix(face.albedo, rubble.albedo, shelf);
        let stone_mean = layers.means[STRATA].rgb;
        let bed = hash21(vec2<f32>(floor(level * 7.5), 3.0));
        // Seen in the sun a red rock is more red than its colour on the palette.
        let plain = mix(rock(frame), vec3<f32>(luminance(rock(frame))) * vec3<f32>(1.08, 1.0, 0.84), 0.45);
        let hue = mix(plain, tone.color, 0.30) * (1.02 + bed * 0.34);
        stone = mix(stone, stone / stone_mean * hue, 0.8);
        stone = mix(stone, hue * (0.90 + rubble.height * 0.25), bare * 0.38 * (1.0 - shelf));
        stone *= 1.0 - crack * 0.34 * (1.0 - shelf);
        // Weather bleaches the uppermost bed, which draws the edge of the drop.
        stone *= 1.0 + smoothstep(0.02, 0.45, site.verge) * 0.30;
        // Earth gathers on the ledges and something always roots in it.
        let rooted = smoothstep(0.50, 0.66, value_noise(p * 0.42 + 23.0) * 0.7 + value_noise(p * 1.9) * 0.3 + (uphill.y - 0.78) * 0.9) * smoothstep(0.62, 0.82, uphill.y);
        let scrub = mix(tone.color, lush(frame), 0.35) * (0.8 + rubble.height * 0.5);
        stone = mix(stone, scrub, rooted * (1.0 - b.w) * 0.7);
        // Rain draws dark streaks down from the lip.
        stone *= 1.0 - smoothstep(0.55, 0.8, value_noise(vec2<f32>(run * 1.9, world.y * 0.10 + 3.0))) * 0.12 * (1.0 - shelf);
        // The underside of a ledge sees cold sky and little of it.
        let under = clamp(-face.slope.y * 0.8, 0.0, 1.0) * (1.0 - shelf);
        stone *= mix(vec3<f32>(1.0), vec3<f32>(0.70, 0.70, 0.71), under);
        let tangent = select(vec3<f32>(1.0, 0.0, 0.0), vec3<f32>(0.0, 0.0, 1.0), across > 0.5);
        let bump = mix(tangent * face.slope.x - vec3<f32>(0.0, 1.0, 0.0) * face.slope.y,
            vec3<f32>(rubble.slope.x, 0.0, rubble.slope.y), shelf);
        let carved = normalize(uphill - (bump - uphill * dot(bump, uphill)) * mix(0.4, 0.85, relief_keep));
        let edge = smoothstep(0.35, 0.65, crag + (mix(face.height, rubble.height, shelf) - height) * 0.35);
        albedo = mix(albedo, stone, edge);
        normal = normalize(mix(normal, carved, edge));
        roughness = mix(roughness, mix(face.roughness, rubble.roughness, shelf), edge);
        occlusion = mix(occlusion, mix(face.occlusion, rubble.occlusion, shelf), edge);
        height = mix(height, face.height, edge);
    }

    if white > 0.02 {
        var drifts = read_turned(SNOW, footing(plane, SNOW), frame.wind.xy, 0.9);
        let far_drifts = read_turned(SNOW, footing(plane, SNOW), normalize(frame.wind.xy + vec2<f32>(-frame.wind.y, frame.wind.x) * 0.35), 0.37);
        let blown = smoothstep(0.30, 0.70, value_noise(p * 0.13 + 70.0));
        drifts.albedo = mix(drifts.albedo, far_drifts.albedo, blown * 0.8);
        drifts.height = mix(drifts.height, far_drifts.height, blown * 0.8);
        drifts.slope = mix(drifts.slope, far_drifts.slope, blown * 0.8);
        let cap = smoothstep(0.30, 0.72, white + (drifts.height - height) * 0.30) * 0.94;
        let ice = drifts.albedo / layers.means[SNOW].rgb * snow(frame);
        albedo = mix(albedo, ice * mix(vec3<f32>(0.80, 0.87, 1.0), vec3<f32>(1.0), smoothstep(0.5, 0.75, white)), cap);
        let bump = vec3<f32>(drifts.slope.x, 0.0, drifts.slope.y);
        normal = normalize(mix(normal, normalize(uphill - (bump - uphill * dot(bump, uphill)) * 0.9), cap));
        roughness = mix(roughness, 0.65, cap);
        occlusion = mix(occlusion, drifts.occlusion, cap);
    }

    let burnt = smoothstep(0.08, 0.6, marks.scorch + (0.5 - height) * 0.2);
    let ash = value_noise(p * 3.1) * 0.05 + 0.02;
    albedo = mix(albedo, vec3<f32>(ash, ash * 0.92, ash * 0.85), burnt * 0.85);
    let churned = smoothstep(0.1, 0.7, marks.churn + (0.5 - height) * 0.35);
    albedo = mix(albedo, albedo * vec3<f32>(0.52, 0.34, 0.27), churned * 0.8);

    // The swash leaves sand and banks dark a little way above the water, and
    // hollows hold the wet longest.
    let lap = 0.16 * sin(frame.time.x * 0.8 + ragged.x * 9.0) + frayed.x * 0.3;
    let bank = smoothstep(0.35, 0.65, land.fresh);
    let shore_wet = 1.0 - smoothstep(mix(0.12, 0.02, bank), mix(0.75, 0.55, bank), water.shore + lap * mix(1.0, 0.6, bank));
    let rain = frame.weather.x * mix(1.0, smoothstep(0.65, 0.25, height), 0.5);
    let wet = clamp(max(shore_wet, max(rain, churned * 0.6)), 0.0, 1.0);
    albedo = wetten(albedo, wet * 0.85);
    roughness = mix(roughness, 0.38, wet * 0.8);

    let under_water = smoothstep(0.05, -0.15, water.shore);
    if under_water > 0.0 {
        let lines = caustics(p) * exp(-water.depth * 0.7) * smoothstep(0.05, 0.4, water.depth);
        albedo *= 1.0 + lines * 0.9 * under_water;
    }

    // The ground under a man is trodden, and he keeps the sky off it.
    albedo *= 1.0 - 0.45 * smoothstep(0.1, 0.9, crowd_at(p));
    albedo *= mix(mix(0.72, 0.88, crag), 1.10, smoothstep(0.55, 1.2, relief.open));
    // A layer's own hollows lose the low sun: whatever stands higher along the
    // way to it than the light comes down throws its shadow here.
    let toward = frame.sun_direction.xz / max(length(frame.sun_direction.xz), 0.01);
    let climb = frame.sun_direction.w / max(length(frame.sun_direction.xz), 0.01);
    let sunk = footing(laid.plane, best.x);
    let turned = mat2x2<f32>(laid.along.x, -laid.along.y, laid.along.y, laid.along.x);
    let true_relief = layers.relief[best.x];
    var spans = SPAN;
    let depth = true_relief.x * spans[best.x];
    let here = pow(max(first.height, 0.0), true_relief.y) * depth;
    let reach = depth * 0.45;
    let ahead = textureSampleGrad(albedo_height, layer_sampler, turned * (sunk.uv + toward * reach / spans[best.x]), best.x, turned * sunk.ddx, turned * sunk.ddy).a;
    let blocked = (pow(max(ahead, 0.0), true_relief.y) * depth - here - reach * climb) / max(depth, 0.01);
    let shaded = smoothstep(0.0, 0.35, blocked) * 0.42 * select(1.0, smoothstep(4.0, 9.0, water.shore), best.x == SAND) * relief_keep * mixed.x * (1.0 - crag) * (1.0 - twin * 0.6) * select(1.0, 0.3, best.x == SOIL || best.x == CRACKED);
    albedo *= 1.0 - shaded * (1.0 - quiet);
    // Bare stone has no green to hide the blue of the sky in, so what the sun
    // does not reach would turn violet. Pale dust bounces warm light into it.
    let bare_stone = max(crag, clamp(weight[STRATA] + weight[GRAVEL], 0.0, 1.0) * land.rock);
    let averted = 1.0 - smoothstep(0.0, 0.55, dot(normal, frame.sun_direction.xyz));
    albedo *= mix(vec3<f32>(1.0), vec3<f32>(1.24, 1.07, 0.80), bare_stone * mix(0.45, 1.0, averted) * (1.0 - clamp(white, 0.0, 1.0)));
    if frame.overlay.x > 0.0 {
        albedo = soil_survey(albedo, site.fertility, 1.0 - under_water);
    }
    return Ground(albedo, normal, clamp(roughness, 0.3, 1.0), occlusion * min(relief.open + 0.1, 1.0));
}
