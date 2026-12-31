// Glyph quads sampled from the R8 coverage atlas.

struct Globals {
    viewport: vec2<f32>,
    time: f32,
    scale: f32,
    phys: vec2<f32>,
    bloom: f32,
    glitch: f32,
    dim: f32,
    _pad0: f32,
    mouse: vec2<f32>,
    fx: vec4<f32>,
};
@group(0) @binding(0) var<uniform> g: Globals;
@group(1) @binding(0) var samp: sampler;
@group(1) @binding(1) var atlas: texture_2d<f32>;

struct VOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) @interpolate(flat) color: vec4<f32>,
};

@vertex
fn vs_main(
    @builtin(vertex_index) vi: u32,
    @location(0) rect: vec4<f32>,
    @location(1) uvr: vec4<f32>,
    @location(2) color: vec4<f32>,
) -> VOut {
    let corners = array<vec2<f32>, 6>(
        vec2<f32>(0.0, 0.0), vec2<f32>(1.0, 0.0), vec2<f32>(0.0, 1.0),
        vec2<f32>(1.0, 0.0), vec2<f32>(1.0, 1.0), vec2<f32>(0.0, 1.0),
    );
    let c = corners[vi];
    let p = rect.xy + c * rect.zw;
    let ndc = vec2<f32>(p.x / g.viewport.x * 2.0 - 1.0, 1.0 - p.y / g.viewport.y * 2.0);
    var o: VOut;
    o.clip = vec4<f32>(ndc, 0.0, 1.0);
    o.uv = uvr.xy + c * (uvr.zw - uvr.xy);
    o.color = color;
    return o;
}

@fragment
fn fs_main(in: VOut) -> @location(0) vec4<f32> {
    let cov = textureSample(atlas, samp, in.uv).r;
    let a = in.color.a * cov;
    let lin = pow(max(in.color.rgb, vec3<f32>(0.0)), vec3<f32>(2.2)) * a;
    return vec4<f32>(lin, a);
}
