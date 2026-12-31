// Post processing: bloom bright pass, separable gaussian blur, final composite.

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

@group(0) @binding(0) var samp: sampler;
@group(0) @binding(1) var src: texture_2d<f32>;

@fragment
fn fs_bright(in: FOut) -> @location(0) vec4<f32> {
    let ts = vec2<f32>(textureDimensions(src));
    let o = 0.5 / max(ts, vec2<f32>(1.0));
    let uv = in.uv;
    var c = textureSample(src, samp, uv + vec2<f32>(-o.x, -o.y)).rgb;
    c += textureSample(src, samp, uv + vec2<f32>(o.x, -o.y)).rgb;
    c += textureSample(src, samp, uv + vec2<f32>(-o.x, o.y)).rgb;
    c += textureSample(src, samp, uv + vec2<f32>(o.x, o.y)).rgb;
    c *= 0.25;
    let l = dot(c, vec3<f32>(0.2126, 0.7152, 0.0722));
    let k = max(l - 0.9, 0.0) / max(l, 0.0001);
    return vec4<f32>(c * k, 1.0);
}

@fragment
fn fs_blur_h(in: FOut) -> @location(0) vec4<f32> {
    let ts = 1.0 / max(vec2<f32>(textureDimensions(src)), vec2<f32>(1.0));
    let w = array<f32, 5>(0.227027, 0.1945946, 0.1216216, 0.054054, 0.016216);
    var c = textureSample(src, samp, in.uv).rgb * w[0];
    for (var i = 1; i < 5; i = i + 1) {
        let off = vec2<f32>(f32(i) * ts.x * 1.0, 0.0);
        c += textureSample(src, samp, in.uv + off).rgb * w[i];
        c += textureSample(src, samp, in.uv - off).rgb * w[i];
    }
    return vec4<f32>(c, 1.0);
}

@fragment
fn fs_blur_v(in: FOut) -> @location(0) vec4<f32> {
    let ts = 1.0 / max(vec2<f32>(textureDimensions(src)), vec2<f32>(1.0));
    let w = array<f32, 5>(0.227027, 0.1945946, 0.1216216, 0.054054, 0.016216);
    var c = textureSample(src, samp, in.uv).rgb * w[0];
    for (var i = 1; i < 5; i = i + 1) {
        let off = vec2<f32>(0.0, f32(i) * ts.y * 1.0);
        c += textureSample(src, samp, in.uv + off).rgb * w[i];
        c += textureSample(src, samp, in.uv - off).rgb * w[i];
    }
    return vec4<f32>(c, 1.0);
}

