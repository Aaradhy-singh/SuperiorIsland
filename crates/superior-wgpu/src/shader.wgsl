struct FrameParams {
    u_canvas: vec4<f32>,
    u_body: vec4<f32>,
    u_scalars: vec4<f32>,
    u_flags: vec4<f32>,
    u_shadow: vec4<f32>,
    u_top_color: vec4<f32>,
    u_bottom_color: vec4<f32>,
    u_accent_color: vec4<f32>,
    u_secondary_color: vec4<f32>,
    u_border_color: vec4<f32>,
};

@group(0) @binding(0)
var<uniform> params: FrameParams;

@group(0) @binding(0)
var ui_tex: texture_2d<f32>;
@group(0) @binding(1)
var ui_samp: sampler;

struct VsOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
};

@vertex
fn vs_main(@builtin(vertex_index) vid: u32) -> VsOut {
    var out: VsOut;
    let x = f32((vid << 1u) & 2u);
    let y = f32(vid & 2u);
    out.uv = vec2<f32>(x, y);
    out.pos = vec4<f32>(x * 2.0 - 1.0, 1.0 - y * 2.0, 0.0, 1.0);
    return out;
}

fn sd_rounded_box(p: vec2<f32>, half_size: vec2<f32>, r: f32) -> f32 {
    let q = abs(p) - half_size + vec2<f32>(r, r);
    return length(max(q, vec2<f32>(0.0, 0.0))) + min(max(q.x, q.y), 0.0) - r;
}

fn hash21(p_in: vec2<f32>) -> f32 {
    var p = fract(p_in * vec2<f32>(123.34, 456.21));
    p = p + dot(p, p + 45.32);
    return fract(p.x * p.y);
}

fn noise2d(p: vec2<f32>) -> f32 {
    let i = floor(p);
    let f = fract(p);
    let u = f * f * (3.0 - 2.0 * f);
    let a = hash21(i);
    let b = hash21(i + vec2<f32>(1.0, 0.0));
    let c = hash21(i + vec2<f32>(0.0, 1.0));
    let d = hash21(i + vec2<f32>(1.0, 1.0));
    return mix(mix(a, b, u.x), mix(c, d, u.x), u.y);
}

fn fbm3(p_in: vec2<f32>) -> f32 {
    var p = p_in;
    var sum = 0.0;
    var amp = 0.52;
    for (var i = 0; i < 3; i = i + 1) {
        sum = sum + amp * noise2d(p);
        p = vec2<f32>(p.x * 1.98 - p.y * 0.62, p.x * 0.62 + p.y * 1.98) + vec2<f32>(7.3, 4.1);
        amp = amp * 0.5;
    }
    return sum;
}

@fragment
fn ps_main(in: VsOut) -> @location(0) vec4<f32> {
    let pixel = in.uv * params.u_canvas.xy;
    if (pixel.x > params.u_canvas.z || pixel.y > params.u_canvas.w) {
        return vec4<f32>(0.0, 0.0, 0.0, 0.0);
    }

    let body_origin = params.u_body.xy;
    let body_size = params.u_body.zw;
    if (body_size.x <= 1.0 || body_size.y <= 1.0) {
        return vec4<f32>(0.0, 0.0, 0.0, 0.0);
    }

    let center = body_origin + body_size * 0.5;
    let half_size = body_size * 0.5;
    let radius = min(params.u_scalars.x, min(half_size.x, half_size.y));
    let dist = sd_rounded_box(pixel - center, half_size, radius);
    let aa = max(1.0, length(vec2<f32>(dpdx(dist), dpdy(dist))));

    var shadow_a = 0.0;
    if (dist > -1.0) {
        let clip_top = params.u_shadow.x > 0.5 && pixel.y < body_origin.y;
        if (!clip_top) {
            let s_dist = sd_rounded_box(pixel - center - vec2<f32>(0.0, 3.0), half_size, radius);
            if (s_dist > 0.0) {
                shadow_a = exp(-s_dist * 0.24) * 0.42 * params.u_shadow.y;
            }
        }
    }

    let body_mask = clamp(0.5 - dist / aa, 0.0, 1.0);
    if (body_mask <= 0.001) {
        return vec4<f32>(0.0, 0.0, 0.0, shadow_a);
    }

    let uv = clamp((pixel - body_origin) / body_size, vec2<f32>(0.0, 0.0), vec2<f32>(1.0, 1.0));
    let aspect = body_size.x / max(body_size.y, 1.0);
    let p_aspect = vec2<f32>((uv.x - 0.5) * aspect, uv.y - 0.5);

    let t = params.u_scalars.y;
    let expand_mix = params.u_scalars.z;
    let hover_glow = params.u_scalars.w;
    let pulse = params.u_flags.x;
    let base_alpha = params.u_flags.y;
    let mode = i32(round(params.u_flags.z));
    let is_light = params.u_flags.w > 0.5;

    let top_col = params.u_top_color.rgb;
    let bot_col = params.u_bottom_color.rgb;
    let acc = params.u_accent_color.rgb;
    let sec = params.u_secondary_color.rgb;
    let brd = params.u_border_color.rgb;

    var col = mix(top_col, bot_col, smoothstep(0.0, 1.0, uv.y));
    let base_lum = dot(bot_col, vec3<f32>(0.2126, 0.7152, 0.0722));
    let is_pitch_dark = mode == 7 && base_lum < 0.015 && !is_light;
    if (!is_pitch_dark && mode != 0) {
        let accent_wash = select(0.11 + 0.04 * pulse, 0.06, is_light);
        col = mix(col, acc, exp(-length(p_aspect - vec2<f32>(-0.35 * aspect, -0.35)) * 1.9) * accent_wash);
    }

    let edge_prox = smoothstep(-5.0, -0.4, dist);

    if (mode == 0) {
        let tl = (uv - vec2<f32>(0.20 + 0.05 * sin(t * 0.42), 0.10 + 0.06 * cos(t * 0.31))) * vec2<f32>(1.15, 1.55);
        let br = (uv - vec2<f32>(0.80 + 0.05 * cos(t * 0.36), 0.90 + 0.06 * sin(t * 0.29))) * vec2<f32>(1.15, 1.55);
        let g_tl = exp(-dot(tl, tl) * 4.2);
        let g_br = exp(-dot(br, br) * 4.2);
        let ambient_tl = vec3<f32>(0.169, 0.106, 0.369);
        let ambient_br = vec3<f32>(0.369, 0.106, 0.290);
        let sweep = exp(-pow((uv.x * 0.65 + uv.y * 0.35) - (0.36 + 0.08 * sin(t * 0.55)), 2.0) * 18.0);
        col = col + ambient_tl * (0.42 * g_tl) + ambient_br * (0.36 * g_br);
        col = col + vec3<f32>(1.0, 1.0, 1.0) * (select(0.065, 0.08, is_light) + 0.14 * sweep * (0.65 + 0.35 * hover_glow));
        col = col + vec3<f32>(0.92, 0.95, 1.0) * (edge_prox * 0.16 * (1.0 - uv.y * 0.65));
        let spec = mix(acc, sec, clamp(uv.x * 0.8 + 0.2 * sin(t * 0.45), 0.0, 1.0));
        col = col + spec * (edge_prox * 0.08 + 0.06 * pulse);
    } else if (mode == 1) {
        let w1 = sin(uv.x * 5.2 + t * 0.85 + cos(uv.y * 3.1 + t * 0.4));
        let b1 = exp(-abs(uv.y - (0.36 + 0.18 * w1)) * 7.2);
        let w2 = cos(uv.x * 4.3 - t * 0.65 + sin(uv.y * 2.6));
        let b2 = exp(-abs(uv.y - (0.64 + 0.16 * w2)) * 6.5);
        col = col + acc * (b1 * (0.32 + 0.14 * pulse)) + sec * (b2 * (0.28 + 0.12 * pulse));
    } else if (mode == 2) {
        let gp = (pixel - body_origin) / 18.0;
        let cell = abs(fract(gp - 0.5) - 0.5) / max(fwidth(gp), vec2<f32>(0.02, 0.02));
        let line_v = 1.0 - min(min(cell.x, cell.y), 1.0);
        let scan = smoothstep(0.0, 0.12, 0.12 - abs(uv.y - fract(t * 0.35)));
        col = col + acc * (line_v * 0.18 + scan * 0.12);
        col = col + sec * (edge_prox * 0.16);
    } else if (mode == 3) {
        let q = p_aspect * 2.2;
        let f1 = fbm3(q + vec2<f32>(t * 0.18, -t * 0.12));
        let f2 = fbm3(q * 1.4 - vec2<f32>(t * 0.14, t * 0.16) + vec2<f32>(f1, f1));
        col = col + mix(acc, sec, clamp(f2 * 1.3 - 0.2, 0.0, 1.0)) * (smoothstep(0.38, 0.85, f2) * (0.34 + 0.14 * pulse));
    } else if (mode == 4) {
        let ang = atan2(p_aspect.y, p_aspect.x) + t * 0.35;
        let r_d = length(p_aspect);
        let disp = 0.5 + 0.5 * cos(vec3<f32>(ang * 2.0) + vec3<f32>(0.0, 2.094, 4.188) + r_d * 5.0);
        col = col + mix(acc, disp, 0.55) * (edge_prox * 0.22 + exp(-r_d * 2.2) * 0.14);
    } else if (mode == 5) {
        let cp = p_aspect * 3.8;
        let w = sin(cp.x * 2.1 + sin(cp.y * 2.4 + t * 1.4)) + sin(cp.y * 2.6 - t * 1.1);
        let ridge = pow(max(0.0, 1.0 - abs(w) * 0.45), 3.0);
        col = col + mix(acc, sec, 0.35) * (ridge * (0.28 + 0.12 * pulse));
    } else if (mode == 6) {
        let d_sun = length(uv - vec2<f32>(0.5, 0.18 + 0.12 * expand_mix));
        let corona = exp(-d_sun * 2.9);
        let wave = 0.5 + 0.5 * sin(d_sun * 18.0 - t * 1.8);
        col = col + acc * (corona * (0.34 + 0.12 * wave + 0.12 * pulse)) + sec * (corona * 0.14);
    } else if (mode == 7) {
        if (base_lum >= 0.015) {
            let grain = (hash21(floor(pixel)) - 0.5) * 0.024;
            let sheen = exp(-pow((uv.y - 0.18) * 3.4, 2.0)) * select(0.07, 0.16, is_light);
            col = col + vec3<f32>(grain + sheen);
            col = col + mix(acc, sec, uv.x) * (edge_prox * 0.08);
        }
    } else {
        for (var layer = 0; layer < 3; layer = layer + 1) {
            let lf = f32(layer);
            let scale = mix(10.0, 22.0, lf * 0.5);
            let sp = (pixel - body_origin) / scale + vec2<f32>(sin(t * 0.35 + lf * 2.1) * 0.45, -t * (0.65 + lf * 0.3));
            let cell_id = floor(sp);
            let h = hash21(cell_id + vec2<f32>(lf * 17.0, 3.0));
            if (h > 0.72) {
                let offset = vec2<f32>(hash21(cell_id + 1.7), hash21(cell_id + 5.3)) * 0.55 + 0.22;
                let fd = length(fract(sp) - offset);
                let flake = smoothstep(0.24, 0.04, fd);
                col = col + mix(vec3<f32>(1.0, 1.0, 1.0), acc, lf * 0.25) * (flake * 0.34);
            }
        }
    }

    if (hover_glow > 0.005) {
        let hg = exp(-length(p_aspect) * 2.0) * select(0.18, 0.04, is_pitch_dark) * hover_glow;
        col = col + acc * hg;
    }

    let rim = smoothstep(2.0, 0.0, abs(dist + 0.6));
    let top_spec = smoothstep(2.2, 0.0, abs(pixel.y - (body_origin.y + 1.0))) * smoothstep(-2.0, 0.0, dist);
    let base_border = select(brd, vec3<f32>(0.88, 0.91, 0.98) * 0.34, mode == 0 && !is_light);
    col = mix(col, base_border, rim * select(0.55, 0.38, is_light));
    col = col + vec3<f32>(1.0, 1.0, 1.0) * (top_spec * select(0.18, 0.42, is_light));

    let out_a = mix(shadow_a, clamp(base_alpha + hover_glow * 0.04, 0.58, 0.99), body_mask);
    let final_rgb = clamp(col * body_mask, vec3<f32>(0.0, 0.0, 0.0), vec3<f32>(1.0, 1.0, 1.0));
    return vec4<f32>(final_rgb * out_a, out_a);
}

@fragment
fn ps_ui(in: VsOut) -> @location(0) vec4<f32> {
    return textureSample(ui_tex, ui_samp, in.uv);
}
