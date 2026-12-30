// Final composite: scene + bloom, chromatic aberration, glitch slices, scanlines,
// film grain, vignette and a soft shoulder tone curve.

struct Globals {
    viewport: vec2<f32>,
    time: f32,
    scale: f32,
    phys: vec2<f32>,
    bloom: f32,
    glitch: f32,
    dim: f32,
    mouse: vec2<f32>,
    pad: vec2<f32>,
};
@group(0) @binding(0) var<uniform> g: Globals;
@group(1) @binding(0) var c_samp: sampler;
@group(1) @binding(1) var scene: texture_2d<f32>;
@group(1) @binding(2) var b0: texture_2d<f32>;
@group(1) @binding(3) var b1: texture_2d<f32>;
@group(1) @binding(4) var b2: texture_2d<f32>;
@group(1) @binding(5) var b3: texture_2d<f32>;

struct FOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) uv: vec2<f32>,
};

@vertex
fn vs_full(@builtin(vertex_index) vi: u32) -> FOut {
    let pos = array<vec2<f32>, 3>(
        vec2<f32>(-1.0, -1.0), vec2<f32>(3.0, -1.0), vec2<f32>(-1.0, 3.0),
    );
    let p = pos[vi];
    var o: FOut;
    o.clip = vec4<f32>(p, 0.0, 1.0);
    o.uv = vec2<f32>((p.x + 1.0) * 0.5, (1.0 - p.y) * 0.5);
    return o;
}

fn hash12(p: vec2<f32>) -> f32 {
    return fract(sin(dot(p, vec2<f32>(12.9898, 78.233))) * 43758.5453);
}

@fragment
fn fs_composite(in: FOut) -> @location(0) vec4<f32> {
    let uv = in.uv;
    let dir = uv - vec2<f32>(0.5, 0.5);
    // No chromatic aberration in normal rendering; only during glitch events.
    let ca = g.glitch * 0.01;
    let uvr = uv + dir * ca;
    let uvb = uv - dir * ca;

    let cr = textureSample(scene, c_samp, uvr).r;
    let cg = textureSample(scene, c_samp, uv).g;
    let cb = textureSample(scene, c_samp, uvb).b;
    var col = vec3<f32>(cr, cg, cb);

    // Horizontal glitch slices.
    if (g.glitch > 0.01) {
        let band = floor(uv.y * 30.0);
        let hb = hash12(vec2<f32>(band, floor(g.time * 24.0)));
        if (hb > 1.0 - g.glitch * 0.4) {
            let shift = (hash12(vec2<f32>(band * 3.1, floor(g.time * 30.0))) - 0.5) * 0.08 * g.glitch;
            col = textureSample(scene, c_samp, vec2<f32>(uv.x + shift, uv.y)).rgb;
        }
    }

    let bl = textureSample(b0, c_samp, uv).rgb * 0.42
        + textureSample(b1, c_samp, uv).rgb * 0.30
        + textureSample(b2, c_samp, uv).rgb * 0.22
        + textureSample(b3, c_samp, uv).rgb * 0.18;
    col += bl * g.bloom;
    col *= 1.0 - g.dim * 0.72;

    // Very subtle scanlines (kept faint so text stays crisp).
    let line = 0.5 + 0.5 * sin(uv.y * g.phys.y + g.time * 1.2);
    col *= 1.0 - 0.011 * line;

    // Faint film grain.
    let gr = hash12(uv * g.phys + vec2<f32>(g.time * 61.0, g.time * 37.0)) - 0.5;
    col += vec3<f32>(gr * 0.004);

    // Vignette.
    let v = smoothstep(1.15, 0.35, length(dir * vec2<f32>(1.0, 1.1)));
    col *= mix(0.76, 1.0, v);

    // Soft shoulder to tame HDR overshoot.
    col = col / (1.0 + col * 0.12);
    return vec4<f32>(max(col, vec3<f32>(0.0)), 1.0);
}