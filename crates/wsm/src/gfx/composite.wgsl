// Final composite: scene + bloom, chromatic aberration, localized glitch,
// one-shot CRT pulse, scanlines, film grain, vignette and soft tone curve.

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
    fx2: vec4<f32>,
    fx3: vec4<f32>,
    crt: vec4<f32>,
    crt_rect: vec4<f32>,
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

// Tear bands sideways and snap others to a coarse pixel grid, clamped inside
// the region so nothing from outside bleeds in.
fn glitch_px(px_in: vec2<f32>, rmin: vec2<f32>, rmax: vec2<f32>, strength: f32, seed: f32, ft: f32) -> vec2<f32> {
    var p = px_in;
    let band_sz = 2.0 + floor(hash12(vec2<f32>(ft, 3.17 + seed)) * 5.0);
    let band = floor((p.y - rmin.y) / band_sz);
    let sd = vec2<f32>(band, ft + seed * 13.0);
    let gate = 0.66 - 0.30 * strength;
    if (hash12(sd * vec2<f32>(0.73, 1.31) + vec2<f32>(11.0 + seed, 0.0)) > gate) {
        let mag = 6.0 + 20.0 * strength;
        p.x += (hash12(sd * vec2<f32>(2.37, 0.77) + vec2<f32>(5.0 + seed, 3.0)) - 0.5) * mag;
    }
    let bh = hash12(sd * vec2<f32>(5.1, 1.91) + vec2<f32>(2.0 + seed, 7.0));
    if (bh > 0.46) {
        let bs = 3.0 + floor(hash12(sd + vec2<f32>(4.0 + seed, 9.0)) * 3.0);
        let cell = vec2<f32>(bs, bs);
        p = (floor(p / cell) + 0.5) * cell;
    }
    return clamp(p, rmin + vec2<f32>(0.5, 0.5), rmax - vec2<f32>(0.5, 0.5));
}

@fragment
fn fs_composite(in: FOut) -> @location(0) vec4<f32> {
    let uv = in.uv;
    let px = uv * g.viewport;
    var src_px = px;
    var local = 0.0;
    var ambient_local = 0.0;
    var crt_amt = 0.0;
    var crt_beam = 0.0;

    // ---- 1. Title-bar brand pixel glitch pulse --------------------------------
    let title_amt = clamp(g.fx.x, 0.0, 1.0);
    let title_region = vec2<f32>(g.fx.y, g.fx.z);
    if (title_amt > 0.01 && px.x <= title_region.x && px.y <= title_region.y) {
        local = title_amt;
        src_px = glitch_px(src_px, vec2<f32>(0.0, 0.0), title_region, local, 0.0, floor(g.time * 20.0));
    }

    // ---- 2. Ambient local glitch at a random page position --------------------
    let agi = clamp(g.fx3.x, 0.0, 1.0);
    let ga_min = g.fx2.xy;
    let ga_max = ga_min + g.fx2.zw;
    if (agi > 0.01 && g.fx2.z > 1.0 && px.x >= ga_min.x && px.x <= ga_max.x && px.y >= ga_min.y && px.y <= ga_max.y) {
        ambient_local = agi;
        let ft2 = floor(g.time * 18.0 + g.fx3.z * 0.37);
        src_px = glitch_px(src_px, ga_min, ga_max, ambient_local * 0.9, g.fx3.z, ft2);
    }

    // ---- 3. One-shot CRT / scanline pulse (title region or full window) -------
    if (g.crt.x > 0.01) {
        let full = g.crt.z > 0.5;
        let rr_min = select(g.crt_rect.xy, vec2<f32>(0.0, 0.0), full);
        let rr_max = select(g.crt_rect.xy + g.crt_rect.zw, g.viewport, full);
        if (px.x >= rr_min.x && px.x <= rr_max.x && px.y >= rr_min.y && px.y <= rr_max.y) {
            var mask = 1.0;
            if (!full) {
                let ed = min(min(px.x - rr_min.x, rr_max.x - px.x), min(px.y - rr_min.y, rr_max.y - px.y));
                mask = smoothstep(0.0, 16.0, ed);
            }
            crt_amt = g.crt.x * mask;
            let prog = clamp(g.crt.y, 0.0, 1.0);
            let seed = g.crt.w;
            let ft = floor(g.time * 30.0 + seed * 7.0);
            // Sparse horizontal tearing rows. Full-window CRT stays subtle so
            // labels remain readable; the title-region pulse can tear a bit more.
            let row = floor(px.y / 2.0);
            let rh = hash12(vec2<f32>(row, ft));
            let jit_gate = select(0.92 - 0.08 * crt_amt, 0.975 - 0.03 * crt_amt, full);
            let jit_mag = select(3.0 + 6.0 * crt_amt, 1.2 + 2.6 * crt_amt, full);
            if (rh > jit_gate) {
                src_px.x += (hash12(vec2<f32>(row * 1.73, ft * 0.5 + seed)) - 0.5) * jit_mag * crt_amt;
            }
            // Single rolling scan beam (not a loop; tied to pulse progress).
            let roll = fract(prog * 1.2 + seed * 0.173);
            let beam_y = rr_min.y + roll * (rr_max.y - rr_min.y);
            crt_beam = exp(-pow((px.y - beam_y) * 0.10, 2.0)) * (1.0 - prog * 0.35);
            let cl = src_px / g.viewport;
            let cmin = rr_min / g.viewport + vec2<f32>(0.5, 0.5) / g.viewport;
            let cmax = rr_max / g.viewport - vec2<f32>(0.5, 0.5) / g.viewport;
            src_px = clamp(src_px, vec2<f32>(cmin.x * g.viewport.x, cmin.y * g.viewport.y), vec2<f32>(cmax.x * g.viewport.x, cmax.y * g.viewport.y));
        }
    }

    let src_uv = src_px / g.viewport;
    let dir = uv - vec2<f32>(0.5, 0.5);
    // Chromatic aberration: global events + local glitches + CRT.
    let ca = g.glitch * 0.01;
    let crt_full = g.crt.z > 0.5;
    let crt_ca_px = select(crt_amt * (1.6 + 2.4 * crt_amt), crt_amt * (0.7 + 1.5 * crt_amt), crt_full);
    let ca_x = (local * (1.5 + 3.0 * local)
        + ambient_local * (2.0 + 3.5 * ambient_local)
        + crt_ca_px) / g.viewport.x;
    let uvr = src_uv + dir * ca + vec2<f32>(ca_x, 0.0);
    let uvb = src_uv - dir * ca - vec2<f32>(ca_x, 0.0);

    let cr = textureSample(scene, c_samp, uvr).r;
    let cg = textureSample(scene, c_samp, src_uv).g;
    let cb = textureSample(scene, c_samp, uvb).b;
    var col = vec3<f32>(cr, cg, cb);

    // Horizontal glitch slices (global system-event glitch).
    if (g.glitch > 0.01) {
        let band = floor(uv.y * 30.0);
        let hb = hash12(vec2<f32>(band, floor(g.time * 24.0)));
        if (hb > 1.0 - g.glitch * 0.4) {
            let shift = (hash12(vec2<f32>(band * 3.1, floor(g.time * 30.0))) - 0.5) * 0.08 * g.glitch;
            col = textureSample(scene, c_samp, vec2<f32>(src_uv.x + shift, src_uv.y)).rgb;
        }
    }

    // Sparse tinted pixel blocks and scan flicker during local glitch pulses.
    if (local > 0.0) {
        let ft = floor(g.time * 20.0);
        let blk = floor(src_px / 4.0);
        let nh = hash12(vec2<f32>(blk.x * 0.17 + blk.y * 3.1, ft * 2.0));
        if (nh > 0.93) {
            let tint = select(vec3<f32>(0.05, 0.98, 1.0), vec3<f32>(1.0, 0.16, 0.85), nh > 0.965);
            col = mix(col, col * 0.35 + tint * 0.55, 0.45 * local);
        }
        let scan = 0.86 + 0.14 * sin(src_px.y * 1.7 - g.time * 34.0);
        col *= mix(1.0, scan, 0.45 * local);
    }
    if (ambient_local > 0.0) {
        let ft = floor(g.time * 18.0 + g.fx3.z * 0.37);
        let blk = floor(src_px / 4.0);
        let nh = hash12(vec2<f32>(blk.x * 0.21 + blk.y * 2.7 + g.fx3.z, ft * 2.0));
        if (nh > 0.88) {
            let tint = select(
                select(vec3<f32>(0.05, 0.98, 1.0), vec3<f32>(1.0, 0.16, 0.85), nh > 0.955),
                vec3<f32>(0.62, 0.35, 1.0),
                nh > 0.975
            );
            col = mix(col, col * 0.4 + tint * 0.5, 0.5 * ambient_local);
        }
        let scan = 0.88 + 0.12 * sin(src_px.y * 1.4 - g.time * 30.0 + g.fx3.z);
        col *= mix(1.0, scan, 0.4 * ambient_local);
    }

    // CRT color treatment: scanline contrast, rolling beam, subtle flicker.
    if (crt_amt > 0.001) {
        let scan = 0.5 + 0.5 * sin(src_px.y * 2.2 - g.time * 60.0);
        let scan_depth = select(0.08 + 0.14 * scan, 0.035 + 0.075 * scan, crt_full) * crt_amt;
        col *= 1.0 - scan_depth;
        let beam_gain = select(0.34, 0.17, crt_full) * crt_amt;
        col += vec3<f32>(0.09, 0.36, 0.44) * crt_beam * beam_gain;
        let fl = hash12(vec2<f32>(floor(px.y * 0.5), floor(g.time * 30.0) + g.crt.w));
        if (fl > 0.998) {
            col += vec3<f32>(0.20, 0.40, 0.46) * crt_amt * select(0.22, 0.10, crt_full);
        }
        col *= 1.0 + select(0.05, 0.025, crt_full) * crt_amt * sin(g.time * 90.0 + g.crt.w * 7.0);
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
