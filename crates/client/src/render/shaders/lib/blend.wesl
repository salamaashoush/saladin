import super::noise::{hash22, value_noise};

// Re-sharpens a soft field along a contour that wanders by `warp`. Widths
// never drop under a pixel, so the edge cannot alias.
fn crisp_edge(field: f32, threshold: f32, softness: f32, warp: f32) -> f32 {
    let width = max(softness, fwidth(field) * 0.75);
    return smoothstep(threshold - width, threshold + width, field + warp);
}

// Weights for up to four layers, biased by texture height so gravel pokes
// through sand instead of cross-fading. `depth` is the blend band in height
// units.
fn height_weights(weights: vec4<f32>, heights: vec4<f32>, depth: f32) -> vec4<f32> {
    let raised = weights + heights * step(vec4<f32>(0.001), weights);
    let floor_level = max(max(raised.x, raised.y), max(raised.z, raised.w)) - depth;
    let kept = max(raised - floor_level, vec4<f32>(0.0));
    return kept / max(dot(kept, vec4<f32>(1.0)), 0.0001);
}

fn triplanar_weights(normal: vec3<f32>, sharpness: f32) -> vec3<f32> {
    let w = pow(abs(normal), vec3<f32>(sharpness));
    return w / (w.x + w.y + w.z);
}

// Reoriented normal mapping: lays tangent-space detail over a tangent-space base.
fn blend_normals(base: vec3<f32>, detail: vec3<f32>) -> vec3<f32> {
    let t = base + vec3<f32>(0.0, 0.0, 1.0);
    let u = detail * vec3<f32>(-1.0, -1.0, 1.0);
    return normalize(t * dot(t, u) / t.z - u);
}

// Tangent-space detail projected from above onto a world-space normal.
fn apply_planar_normal(world_normal: vec3<f32>, detail: vec3<f32>, strength: f32) -> vec3<f32> {
    let gradient = vec3<f32>(detail.x, 0.0, detail.y) / max(detail.z, 0.1) * strength;
    return normalize(world_normal + gradient - world_normal * dot(gradient, world_normal));
}

struct HexTile {
    uv_a: vec2<f32>,
    uv_b: vec2<f32>,
    uv_c: vec2<f32>,
    weights: vec3<f32>,
}

// Three randomly offset copies of a tiling texture on a triangle grid, which
// hides its repetition. Sample each uv with the gradients of the original
// uv: textureSampleGrad(t, s, tile.uv_a, dpdx(uv), dpdy(uv)).
fn hex_tile(uv: vec2<f32>, contrast: f32) -> HexTile {
    let skewed = mat2x2<f32>(1.0, 0.0, -0.57735027, 1.15470054) * uv * 3.4641016;
    let base = floor(skewed);
    let f = vec3<f32>(skewed - base, 0.0);
    let third = 1.0 - f.x - f.y;
    let upper = third > 0.0;
    let va = base + select(vec2<f32>(1.0), vec2<f32>(0.0), upper);
    let vb = base + select(vec2<f32>(1.0, 0.0), vec2<f32>(0.0, 1.0), upper);
    let vc = base + select(vec2<f32>(0.0, 1.0), vec2<f32>(1.0, 0.0), upper);
    let raw = select(vec3<f32>(-third, 1.0 - f.y, 1.0 - f.x), vec3<f32>(third, f.y, f.x), upper);
    let sharp = pow(max(raw, vec3<f32>(0.0)), vec3<f32>(contrast));
    return HexTile(uv + hash22(va), uv + hash22(vb), uv + hash22(vc), sharp / (sharp.x + sharp.y + sharp.z));
}

// A slow warp of roughly +-0.5 for `crisp_edge`.
fn contour_warp(world: vec2<f32>) -> f32 {
    return value_noise(world * 1.9) * 0.65 + value_noise(world * 5.3 + 11.0) * 0.35 - 0.5;
}
