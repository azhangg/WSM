// Instanced SDF primitives: rounded rects, borders, gradients, rings, arcs, glows.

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

struct Inst {
    @location(0) rect: vec4<f32>,
    @location(1) fill: vec4<f32>,
    @location(2) fill2: vec4<f32>,
    @location(3) border: vec4<f32>,
    @location(4) params: vec4<f32>,   // radius, border_w, glow_radius, flags
    @location(5) params2: vec4<f32>,  // rot, arc_start, arc_end, intensity
};

struct VOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) world: vec2<f32>,
    @location(1) @interpolate(flat) fill: vec4<f32>,
    @location(2) @interpolate(flat) fill2: vec4<f32>,
    @location(3) @interpolate(flat) border: vec4<f32>,
    @location(4) @interpolate(flat) params: vec4<f32>,
    @location(5) @interpolate(flat) params2: vec4<f32>,
    @location(6) @interpolate(flat) rect: vec4<f32>,
};

@vertex
fn vs_main(@builtin(vertex_index) vi: u32, inst: Inst) -> VOut {
    let corners = array<vec2<f32>, 6>(
        vec2<f32>(0.0, 0.0), vec2<f32>(1.0, 0.0), vec2<f32>(0.0, 1.0),
        vec2<f32>(1.0, 0.0), vec2<f32>(1.0, 1.0), vec2<f32>(0.0, 1.0),
    );
    let c = corners[vi];
    let flags = u32(inst.params.w + 0.5);
    var pad = 0.0;
    if ((flags & 8u) != 0u) {
        pad = inst.params.z + 2.0;
    }
    let r = inst.rect;
    let p = vec2<f32>(r.x - pad, r.y - pad) + c * vec2<f32>(r.z + 2.0 * pad, r.w + 2.0 * pad);
    let ndc = vec2<f32>(p.x / g.viewport.x * 2.0 - 1.0, 1.0 - p.y / g.viewport.y * 2.0);

    var o: VOut;
    o.clip = vec4<f32>(ndc, 0.0, 1.0);
    o.world = p;
    o.fill = inst.fill;
    o.fill2 = inst.fill2;
    o.border = inst.border;
    o.params = inst.params;
    o.params2 = inst.params2;
    o.rect = r;
    return o;
}

fn to_lin(c: vec3<f32>) -> vec3<f32> {
    return pow(max(c, vec3<f32>(0.0)), vec3<f32>(2.2));
}

fn rot2(p: vec2<f32>, a: f32) -> vec2<f32> {
    let c = cos(a);
    let s = sin(a);
    return vec2<f32>(p.x * c - p.y * s, p.x * s + p.y * c);
}

fn sd_round_box(p: vec2<f32>, b: vec2<f32>, r: f32) -> f32 {
    let rr = min(r, min(b.x, b.y));
    let q = abs(p) - b + vec2<f32>(rr, rr);
    return length(max(q, vec2<f32>(0.0))) + min(max(q.x, q.y), 0.0) - rr;
}

@fragment
fn fs_main(in: VOut) -> @location(0) vec4<f32> {
    let flags = u32(in.params.w + 0.5);
    let r = in.rect;
    let center = r.xy + r.zw * 0.5;
    // Rotated primitives (flag 32) pass their unrotated half extents in
    // params2.yz while `rect` is the expanded axis-aligned bounding box.
    var h = r.zw * 0.5;
    if ((flags & 32u) != 0u) {
        h = in.params2.yz;
    }
    let radius = in.params.x;
    let border_w = in.params.y;
    let glow_r = in.params.z;
    let intensity = in.params2.w;

    var q = in.world - center;
    if (abs(in.params2.x) > 0.0001) {
        q = rot2(q, -in.params2.x);
    }

    // ---- radial soft glow (additive) ----
    if ((flags & 16u) != 0u) {
        let uv = q / max(h, vec2<f32>(0.001));
        let d = length(uv);
        let a = pow(max(0.0, 1.0 - d), 2.0) * intensity * in.fill.a;
        return vec4<f32>(to_lin(in.fill.rgb) * a, 0.0);
    }

    // ---- box halo glow (additive, outside the box only) ----
    if ((flags & 8u) != 0u) {
        let d = sd_round_box(q, h, radius);
        let fall = clamp(1.0 - d / max(glow_r, 0.01), 0.0, 1.0);
        let outside = smoothstep(-2.5, 0.5, d);
        let a = pow(fall, 2.2) * intensity * in.fill.a * outside;
        return vec4<f32>(to_lin(in.fill.rgb) * a, 0.0);
    }

    // ---- arc ring (progress / loader) ----
    if ((flags & 4u) != 0u) {
        let rad = min(h.x, h.y);
        let thick = max(border_w, 0.5);
        let sdf = length(q) - rad + thick * 0.5;
        let outer = clamp(0.5 - sdf, 0.0, 1.0);
        let inner = clamp(0.5 - (sdf + thick), 0.0, 1.0);
        let ring = outer - inner;
        let ang = atan2(q.x, -q.y) / 6.2831853;
        var a01 = ang;
        if (a01 < 0.0) {
            a01 += 1.0;
        }
        let a0 = in.params2.y;
        let a1 = in.params2.z;
        let feather = 0.006;
        let m = smoothstep(a0 - feather, a0 + feather, a01)
            * (1.0 - smoothstep(a1 - feather, a1 + feather, a01));
        let al = ring * m * in.fill.a;
        return vec4<f32>(to_lin(in.fill.rgb) * al, al);
    }

    // ---- rounded box fill + border ----
    let d = sd_round_box(q, h, radius);
    let aa = 0.7;
    let outer = clamp(0.5 - d / aa, 0.0, 1.0);
    let inner = clamp(0.5 - (d + border_w) / aa, 0.0, 1.0);

    var fill = in.fill;
    if ((flags & 1u) != 0u) {
        let t = clamp((in.world.y - r.y) / max(r.w, 0.001), 0.0, 1.0);
        fill = mix(in.fill, in.fill2, t);
    } else if ((flags & 2u) != 0u) {
        let t = clamp((in.world.x - r.x) / max(r.z, 0.001), 0.0, 1.0);
        fill = mix(in.fill, in.fill2, t);
    }

    var rgb = to_lin(fill.rgb) * (fill.a * inner);
    var alpha = fill.a * inner;
    if (border_w > 0.0) {
        let bb = outer - inner;
        rgb += to_lin(in.border.rgb) * (in.border.a * bb);
        alpha += in.border.a * bb;
    }
    return vec4<f32>(rgb, alpha);
}
