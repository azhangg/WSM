// GPU particle system: compute pass updates 8192 particles, render pass draws
// additive soft sprites. Layout of the storage buffer:
//   [0, 4096)      ambient dust (infinite, wraps around the viewport)
//   [4096, 5120)   data streaks (fast vertical rain)
//   [5120, 6656)   burst pool 0 (event sparks)
//   [6656, 8192)   burst pool 1 (event sparks)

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

struct PParams {
    dt: f32,
    time: f32,
    mouse_active: f32,
    pad0: f32,
    mouse: vec2<f32>,
    pad1: vec2<f32>,
    burst0: vec4<f32>,   // origin.xy, count, seed
    burst0b: vec4<f32>,  // power, color, radius, unused
    burst1: vec4<f32>,
    burst1b: vec4<f32>,
};

struct Particle {
    pos: vec2<f32>,
    vel: vec2<f32>,
    life: f32,
    max_life: f32,
    seed: f32,
    kind: f32,
    col: f32,
    size: f32,
};

const DUST: u32 = 4096u;
const STREAK: u32 = 1024u;
const BURST0: u32 = 5120u;
const BURST1: u32 = 6656u;
const SLOT: u32 = 1536u;
const TOTAL: u32 = 8192u;

@group(0) @binding(1) var<uniform> pp: PParams;
@group(0) @binding(2) var<storage, read_write> parts: array<Particle>;

fn h11(x: f32) -> f32 {
    return fract(sin(x * 12.9898 + 78.233) * 43758.5453);
}

@compute @workgroup_size(64)
fn cs_main(@builtin(global_invocation_id) gid: vec3<u32>) {
    let i = gid.x;
    if (i >= TOTAL) {
        return;
    }
    var p = parts[i];
    let vp = g.viewport;
    let dt = min(pp.dt, 0.05);

    if (p.kind < 0.5) {
        // Ambient dust with slow flow and mouse repulsion.
        let ph = p.seed * 6.2831;
        p.vel = vec2<f32>(
            sin(g.time * 0.23 + ph) * 10.0 + 5.0,
            -5.0 - h11(p.seed * 3.1) * 7.0 + cos(g.time * 0.17 + ph * 1.7) * 4.0,
        );
        p.pos += p.vel * dt;
        if (p.pos.x > vp.x + 12.0) { p.pos.x = -12.0; }
        if (p.pos.x < -12.0) { p.pos.x = vp.x + 12.0; }
        if (p.pos.y < -12.0) { p.pos.y = vp.y + 12.0; }
        if (p.pos.y > vp.y + 12.0) { p.pos.y = -12.0; }
        if (pp.mouse_active > 0.5) {
            let d = p.pos - pp.mouse;
            let dl = length(d);
            if (dl < 120.0 && dl > 0.5) {
                p.pos += (d / dl) * (120.0 - dl) * dt * 1.8;
            }
        }
    } else if (p.kind < 1.5) {
        // Data streaks.
        let sp = 70.0 + 190.0 * h11(p.seed * 5.3);
        p.pos.y += sp * dt;
        p.pos.x += sin(g.time * 0.7 + p.seed * 40.0) * 8.0 * dt;
        if (p.pos.y > vp.y + 80.0) {
            p.pos.y = -80.0;
            p.pos.x = h11(p.seed * 9.7 + floor(g.time * 0.3)) * vp.x;
        }
        if (p.pos.x > vp.x + 10.0) { p.pos.x = -10.0; }
        if (p.pos.x < -10.0) { p.pos.x = vp.x + 10.0; }
    } else {
        // Burst particles: simulate live particles, respawn dead ones on request.
        if (p.life < p.max_life) {
            p.life += dt;
            if (p.life >= p.max_life) {
                p.pos = vec2<f32>(-5000.0, -5000.0);
                p.vel = vec2<f32>(0.0, 0.0);
                p.life = p.max_life;
            } else {
                p.vel = p.vel * (1.0 - 1.5 * dt);
                p.vel.y += 30.0 * dt;
                p.pos += p.vel * dt;
            }
        } else {
            var do_spawn = false;
            var origin = vec2<f32>(0.0, 0.0);
            var seed = 0.0;
            var power = 1.0;
            var col = 0.0;
            var radius = 4.0;
            if (i >= BURST0 && i < BURST0 + SLOT) {
                let c = u32(pp.burst0.z + 0.5);
                if (i - BURST0 < c) {
                    origin = pp.burst0.xy;
                    seed = pp.burst0.w;
                    power = pp.burst0b.x;
                    col = pp.burst0b.y;
                    radius = pp.burst0b.z;
                    do_spawn = true;
                }
            } else if (i >= BURST1 && i < BURST1 + SLOT) {
                let c = u32(pp.burst1.z + 0.5);
                if (i - BURST1 < c) {
                    origin = pp.burst1.xy;
                    seed = pp.burst1.w;
                    power = pp.burst1b.x;
                    col = pp.burst1b.y;
                    radius = pp.burst1b.z;
                    do_spawn = true;
                }
            }
            if (do_spawn) {
                let r1 = h11(seed + f32(i) * 0.173);
                let r2 = h11(seed * 1.7 + f32(i) * 0.311);
                let r3 = h11(seed * 2.3 + f32(i) * 0.057);
                let ang = r1 * 6.2831853;
                let dist = sqrt(r2) * radius;
                p.pos = origin + vec2<f32>(cos(ang), sin(ang)) * dist;
                let ang2 = ang + (r2 - 0.5) * 1.4;
                let speed = (45.0 + 250.0 * r3) * power;
                p.vel = vec2<f32>(cos(ang2), sin(ang2)) * speed;
                p.max_life = 0.5 + r1 * 1.2;
                p.life = 0.0;
                p.seed = seed + f32(i) * 0.0137;
                p.kind = 2.0;
                p.col = col;
                p.size = 1.8 + r3 * 2.8;
            }
        }
    }
    parts[i] = p;
}

// ---------------------------------------------------------------------------
// Render
// ---------------------------------------------------------------------------

@group(1) @binding(0) var<storage, read> rparts: array<Particle>;

struct VOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) @interpolate(flat) tint: vec3<f32>,
    @location(2) @interpolate(flat) alpha: f32,
    @location(3) @interpolate(flat) mode: f32,
};

fn burst_tint(col: f32) -> vec3<f32> {
    // sRGB tints; converted to linear in the fragment shader.
    if (col < 0.5) { return vec3<f32>(0.13, 0.95, 1.0); }
    if (col < 1.5) { return vec3<f32>(1.0, 0.25, 0.85); }
    if (col < 2.5) { return vec3<f32>(0.92, 1.0, 0.35); }
    return vec3<f32>(0.85, 0.92, 1.0);
}

@vertex
fn vs_main(@builtin(vertex_index) vi: u32, @builtin(instance_index) ii: u32) -> VOut {
    let corners = array<vec2<f32>, 6>(
        vec2<f32>(0.0, 0.0), vec2<f32>(1.0, 0.0), vec2<f32>(0.0, 1.0),
        vec2<f32>(1.0, 0.0), vec2<f32>(1.0, 1.0), vec2<f32>(0.0, 1.0),
    );
    let c = corners[vi];
    let p = rparts[ii];
    var o: VOut;
    o.uv = c;
    o.mode = 0.0;

    var size = 0.0;
    var alpha = 0.0;
    var tint = vec3<f32>(0.13, 0.95, 1.0);
    var half = vec2<f32>(0.0, 0.0);

    if (p.kind < 0.5) {
        let tw = 0.55 + 0.45 * sin(g.time * (0.7 + p.seed) + p.seed * 30.0);
        size = p.size * (1.0 + 0.4 * tw);
        alpha = (0.12 + 0.32 * h11(p.seed + 4.2)) * tw;
        if (p.col > 0.5) {
            tint = vec3<f32>(1.0, 0.35, 0.85);
        }
        half = vec2<f32>(size, size);
        o.mode = 0.0;
    } else if (p.kind < 1.5) {
        let h = 26.0 + 78.0 * h11(p.seed * 2.9);
        half = vec2<f32>(1.1, h * 0.5);
        alpha = 0.10 + 0.16 * h11(p.seed * 8.1);
        tint = vec3<f32>(0.13, 0.95, 1.0);
        o.mode = 1.0;
    } else {
        if (p.life < p.max_life && p.pos.x > -1000.0) {
            let k = 1.0 - p.life / max(p.max_life, 0.001);
            size = p.size * (0.5 + 0.8 * k);
            alpha = clamp(k * 1.3, 0.0, 1.0);
            tint = burst_tint(p.col);
            half = vec2<f32>(size * 1.7, size * 1.7);
            o.mode = 0.0;
        }
    }

    let center = p.pos;
    // Streaks: head is the bright bottom edge; the tail extends upwards.
    let base = select(center, center - vec2<f32>(0.0, half.y), o.mode > 0.5);
    let p2 = base + (c - vec2<f32>(0.5)) * half * 2.0;
    let ndc = vec2<f32>(p2.x / g.viewport.x * 2.0 - 1.0, 1.0 - p2.y / g.viewport.y * 2.0);
    o.clip = vec4<f32>(ndc, 0.0, 1.0);
    o.tint = tint;
    o.alpha = alpha;
    return o;
}

@fragment
fn fs_main(in: VOut) -> @location(0) vec4<f32> {
    var a = 0.0;
    if (in.mode < 0.5) {
        let d = length(in.uv * 2.0 - vec2<f32>(1.0, 1.0));
        a = pow(max(0.0, 1.0 - d), 2.2);
    } else {
        let dx = abs(in.uv.x * 2.0 - 1.0);
        let wx = pow(max(0.0, 1.0 - dx), 1.6);
        let wy = pow(clamp(in.uv.y, 0.0, 1.0), 1.6);
        a = wx * wy;
    }
    let lin = pow(max(in.tint, vec3<f32>(0.0)), vec3<f32>(2.2));
    let k = a * in.alpha;
    return vec4<f32>(lin * k, 0.0);
}
