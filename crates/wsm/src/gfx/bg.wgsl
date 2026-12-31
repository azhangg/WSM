// Animated cyberpunk backdrop: nebula glows, dot matrix, drifting grid,
// perspective floor grid and horizon glow. Drawn first into the HDR target.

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

struct VOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) uv: vec2<f32>,
};

@vertex
fn vs_main(@builtin(vertex_index) vi: u32) -> VOut {
    let pos = array<vec2<f32>, 3>(
        vec2<f32>(-1.0, -1.0), vec2<f32>(3.0, -1.0), vec2<f32>(-1.0, 3.0),
    );
    let p = pos[vi];
    var o: VOut;
    o.clip = vec4<f32>(p, 0.0, 1.0);
    o.uv = vec2<f32>((p.x + 1.0) * 0.5, (1.0 - p.y) * 0.5);
    return o;
}

fn hash21(p: vec2<f32>) -> f32 {
    return fract(sin(dot(p, vec2<f32>(127.1, 311.7))) * 43758.5453);
}

@fragment
fn fs_main(in: VOut) -> @location(0) vec4<f32> {
    let res = g.viewport;
    let t = g.time;
    let p = in.uv * res;

    // Deep space vertical gradient.
    var col = mix(vec3<f32>(0.004, 0.007, 0.016), vec3<f32>(0.012, 0.02, 0.045), in.uv.y);

    // Slow nebula glows.
    let c1 = vec2<f32>(res.x * 0.10 + sin(t * 0.11) * 50.0, res.y * 0.94 + cos(t * 0.09) * 30.0);
    let c2 = vec2<f32>(res.x * 0.90 + cos(t * 0.07) * 60.0, res.y * 0.08 + sin(t * 0.13) * 30.0);
    let c3 = vec2<f32>(res.x * 0.55 + sin(t * 0.05 + 1.3) * 120.0, res.y * 0.66);
    let d1 = p - c1;
    let d2 = p - c2;
    let d3 = (p - c3) * vec2<f32>(0.55, 1.0);
    col += vec3<f32>(0.02, 0.42, 0.62) * exp(-dot(d1, d1) * 0.0000042) * 0.10;
    col += vec3<f32>(0.62, 0.06, 0.48) * exp(-dot(d2, d2) * 0.0000050) * 0.085;
    col += vec3<f32>(0.20, 0.10, 0.62) * exp(-dot(d3, d3) * 0.0000060) * 0.07;

    // Fine dot matrix with twinkle.
    let cell = floor(p / 26.0);
    let f = fract(p / 26.0) - vec2<f32>(0.5, 0.5);
    let dotm = 1.0 - smoothstep(0.0, 0.09, length(f));
    let tw = 0.3 + 0.7 * (0.5 + 0.5 * sin(t * 0.9 + hash21(cell) * 6.2831));
    col += vec3<f32>(0.08, 0.42, 0.58) * dotm * tw * 0.08;

    // Drifting flat grid in the upper part (very faint).
    let gp = p / vec2<f32>(74.0, 74.0) + vec2<f32>(t * 0.012, t * 0.02);
    let gd = abs(fract(gp - vec2<f32>(0.5, 0.5)) - vec2<f32>(0.5, 0.5)) / max(fwidth(gp), vec2<f32>(0.0001));
    let gl = 1.0 - clamp(min(gd.x, gd.y), 0.0, 1.0);
    col += vec3<f32>(0.05, 0.30, 0.42) * gl * 0.06 * (1.0 - in.uv.y * 0.5);

    // Perspective floor grid.
    let horizon = res.y * 0.60;
    let horizon_glow = exp(-abs(p.y - horizon) * 0.055);
    col += vec3<f32>(0.10, 0.66, 0.86) * horizon_glow * 0.055;
    if (p.y > horizon) {
        let dy = p.y - horizon;
        let depth01 = dy / max(res.y - horizon, 1.0);
        let wz = 150.0 / (dy + 4.0) + t * 1.6;
        let wx = (p.x - res.x * 0.5) * (150.0 / (dy + 4.0)) / 96.0;
        let lz = abs(fract(wz) - 0.5) / max(fwidth(wz), 0.0001);
        let lx = abs(fract(wx) - 0.5) / max(fwidth(wx), 0.0001);
        let line = 1.0 - clamp(min(lz, lx), 0.0, 1.0);
        let fade = smoothstep(0.0, 0.22, depth01) * (1.0 - smoothstep(0.55, 1.0, depth01) * 0.55);
        col += vec3<f32>(0.05, 0.55, 0.78) * line * fade * 0.18;
        // Vertical light shafts rising from the grid.
        let column = floor(p.x / 160.0);
        let ch = hash21(vec2<f32>(column, 3.7));
        let cx = (column + 0.5) * 160.0;
        let beam = exp(-abs(p.x - cx) * 0.05) * smoothstep(0.0, 0.5, ch) * fade;
        col += vec3<f32>(0.5, 0.12, 0.6) * beam * 0.024;
    }

    // Slow sweeping scan bar.
    let sweep = fract(in.uv.y - t * 0.035);
    col += vec3<f32>(0.1, 0.6, 0.8) * exp(-pow((sweep - 0.5) * 14.0, 2.0)) * 0.018;

    return vec4<f32>(max(col, vec3<f32>(0.0)), 1.0);
}
