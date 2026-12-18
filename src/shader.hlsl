cbuffer FrameParams : register(b0)
{
    float4 u_canvas;      // x: canvas_w, y: canvas_h, z: win_w, w: win_h
    float4 u_body;        // x: body_x, y: body_y, z: body_w, w: body_h
    float4 u_scalars;     // x: radius_px, y: time_sec, z: expand_mix, w: hover_glow
    float4 u_flags;       // x: audio_pulse, y: glass_alpha, z: shader_mode, w: is_light
    float4 u_shadow;      // x: clip_top_shadow, y: shadow_strength, z: corner_scale, w: reserved
    float4 u_top_color;
    float4 u_bottom_color;
    float4 u_accent_color;
    float4 u_secondary_color;
    float4 u_border_color;
};

struct VSOut
{
    float4 pos : SV_Position;
};

VSOut vs_main(uint vid : SV_VertexID)
{
    VSOut o;
    float2 p = float2((vid == 1) ? 3.0 : -1.0, (vid == 2) ? -3.0 : 1.0);
    o.pos = float4(p, 0.0, 1.0);
    return o;
}

float sdRoundedBox(float2 p, float2 b, float r)
{
    float2 q = abs(p) - b + r;
    return min(max(q.x, q.y), 0.0) + length(max(q, 0.0)) - r;
}

float hash12(float2 p)
{
    float3 p3 = frac(float3(p.xyx) * 0.1031);
    p3 += dot(p3, p3.yzx + 33.33);
    return frac((p3.x + p3.y) * p3.z);
}

float3 hsv_rainbow(float t)
{
    return 0.52 + 0.48 * cos(6.2831853 * (t + float3(0.0, 0.33, 0.67)));
}

float caustics(float2 uv, float t)
{
    float2 p = uv * 4.2;
    float v = 0.0;
    v += sin(p.x * 1.4 + t * 0.9 + cos(p.y * 1.7 - t * 0.6));
    v += cos(p.y * 1.9 - t * 0.75 + sin(p.x * 1.3 + t * 0.5));
    return pow(max(saturate(1.0 - abs(v) * 0.52), 1e-4), 2.5);
}

float4 ps_main(VSOut input) : SV_Target
{
    float2 px = input.pos.xy;
    if (px.x > u_canvas.z || px.y > u_canvas.w || u_body.z <= 1.0 || u_body.w <= 1.0)
    {
        return float4(0.0, 0.0, 0.0, 0.0);
    }

    float2 center = u_body.xy + u_body.zw * 0.5;
    float2 half_size = max(u_body.zw * 0.5, float2(1.0, 1.0));
    float r = clamp(u_scalars.x, 0.0, min(half_size.x, half_size.y));

    float d = sdRoundedBox(px - center, half_size, r);

    // Smooth sub-pixel coverage for the pill body
    float body_mask = smoothstep(0.75, -0.75, d);

    // Analytical Gaussian drop shadow offset slightly downward
    float2 shadow_center = center + float2(0.0, 2.2);
    float d_shadow = sdRoundedBox(px - shadow_center, half_size + 1.0, r + 1.0);
    float shadow_falloff = exp(-max(d_shadow, 0.0) * max(d_shadow, 0.0) / 38.0);
    float shadow_alpha = saturate(shadow_falloff * 0.42 * u_shadow.y) * (1.0 - body_mask);
    if (u_shadow.x > 0.5 && px.y < u_body.y)
    {
        shadow_alpha = 0.0;
    }

    if (body_mask <= 0.001 && shadow_alpha <= 0.001)
    {
        return float4(0.0, 0.0, 0.0, 0.0);
    }

    float2 uv = saturate((px - u_body.xy) / u_body.zw);
    float2 q = (px - center) / max(min(half_size.x, half_size.y), 1.0);
    float t = u_scalars.y;
    float hover = saturate(u_scalars.w);
    float pulse = saturate(u_flags.x);
    int mode = (int)round(u_flags.z);
    bool light = (u_flags.w > 0.5);

    // Base glass vertical gradient
    float3 col = lerp(u_top_color.rgb, u_bottom_color.rgb, saturate(uv.y * 0.92 + 0.04));

    // Distance inside rim in pixels for curved glass refraction and specular highlights
    float rim_width = clamp(min(half_size.x, half_size.y) * 0.42, 6.0, 18.0);
    float rim_factor = pow(max(saturate(1.0 - max(-d, 0.0) / rim_width), 1e-4), 2.3);
    float border_stroke = exp(-abs(d + 0.55) * 1.65);

    float3 accent = u_accent_color.rgb;
    float3 secondary = u_secondary_color.rgb;

    if (mode == 0)
    {
        // Mode 0: True translucent Liquid Glass — cool #0B0F19 frosted glass with subtle
        // #2B1B5E (top-left) and #5E1B4A (bottom-right) ambient depth + crisp specular edge.
        float2 tl = (uv - float2(0.20 + 0.05 * sin(t * 0.42), 0.10 + 0.06 * cos(t * 0.31))) * float2(1.15, 1.55);
        float2 br = (uv - float2(0.80 + 0.05 * cos(t * 0.36), 0.90 + 0.06 * sin(t * 0.29))) * float2(1.15, 1.55);
        float g_tl = exp(-dot(tl, tl) * 4.2);
        float g_br = exp(-dot(br, br) * 4.2);
        float3 ambient_tl = float3(0.169, 0.106, 0.369); // #2B1B5E
        float3 ambient_br = float3(0.369, 0.106, 0.290); // #5E1B4A
        float sweep = exp(-pow((uv.x * 0.65 + uv.y * 0.35) - (0.36 + 0.08 * sin(t * 0.55)), 2.0) * 18.0);
        col += ambient_tl * (0.42 * g_tl) + ambient_br * (0.36 * g_br);
        col += float3(1.0, 1.0, 1.0) * ((light ? 0.08 : 0.065) + 0.14 * sweep * (0.65 + 0.35 * hover));
        col += float3(0.92, 0.95, 1.0) * (0.20 * rim_factor * (1.0 - uv.y * 0.65));
        float3 spec = lerp(accent, secondary, saturate(uv.x * 0.8 + 0.2 * sin(t * 0.45)));
        col += spec * (0.08 * rim_factor + 0.06 * pulse);
    }
    else if (mode == 1)
    {
        // Mode 1: Aurora Curtains — flowing organic ribbons inside smoked dark glass
        float w1 = sin(uv.x * 4.5 + t * 0.55 + cos(uv.y * 3.2 - t * 0.35));
        float w2 = cos(uv.x * 6.1 - t * 0.42 + sin(uv.y * 4.0 + t * 0.48));
        float ribbon1 = smoothstep(-0.2, 0.85, w1) * (1.0 - abs(uv.y - 0.38 - 0.14 * w2) * 1.5);
        float ribbon2 = smoothstep(-0.1, 0.9, w2) * (1.0 - abs(uv.y - 0.64 + 0.12 * w1) * 1.6);
        col += accent * saturate(ribbon1) * (0.34 + 0.14 * pulse);
        col += secondary * saturate(ribbon2) * (0.30 + 0.12 * hover);
    }
    else if (mode == 2)
    {
        // Mode 2: Neon Cyber — crisp micro-grid & dual-color rotating rim laser sweep
        float2 cell = abs(frac((px - center) / 14.0) - 0.5);
        float grid = (1.0 - smoothstep(0.0, 0.08, min(cell.x, cell.y))) * 0.055;
        col += lerp(accent, secondary, uv.x) * grid;
        float angle = atan2(q.y, q.x);
        float sweep = 0.5 + 0.5 * sin(angle * 2.0 - t * 1.35);
        float3 neon = lerp(accent, secondary, sweep);
        col += neon * (0.28 * rim_factor + 0.58 * border_stroke * (0.7 + 0.3 * pulse));
    }
    else if (mode == 3)
    {
        // Mode 3: Cosmic Nebula — billowing swirling gas clouds & subtle starlight specks
        float2 np = uv * 2.8;
        float n1 = sin(np.x + cos(np.y * 1.5 + t * 0.35)) * cos(np.y - sin(np.x * 1.3 - t * 0.28));
        float n2 = cos(np.x * 1.9 - t * 0.25 + sin(np.y * 2.1 + t * 0.3));
        float fog1 = saturate(n1 * 0.55 + 0.45);
        float fog2 = saturate(n2 * 0.5 + 0.35);
        col += accent * fog1 * 0.26 + secondary * fog2 * 0.24;
        float2 star_cell = floor((px - center) * 0.22);
        float star_rnd = hash12(star_cell);
        if (star_rnd > 0.982)
        {
            float twinkle = 0.55 + 0.45 * sin(t * 2.4 + star_rnd * 40.0);
            col += float3(0.95, 0.97, 1.0) * twinkle * 0.35;
        }
    }
    else if (mode == 4)
    {
        // Mode 4: Prism Iridescence — spectral rainbow refraction along rounded rim
        float phase = uv.x * 0.55 + uv.y * 0.35 + t * 0.14;
        float3 rainbow = hsv_rainbow(phase);
        col += rainbow * (0.22 * rim_factor + 0.42 * border_stroke);
        float gloss = saturate(1.0 - uv.y * 2.6);
        col += float3(1.0, 1.0, 1.0) * (0.10 * gloss);
    }
    else if (mode == 5)
    {
        // Mode 5: Underwater / Bio Caustics — interference ripples in deep translucent glass
        float c1 = caustics(uv, t * 0.65);
        float c2 = caustics(uv * 1.3 + float2(0.4, 0.2), -t * 0.45);
        col += accent * c1 * 0.26 + secondary * c2 * 0.18;
        col += accent * rim_factor * 0.16;
    }
    else if (mode == 6)
    {
        // Mode 6: Solar Horizon / Pulse Glow — warm radial core bloom & atmospheric wave
        float2 glow_center = float2(0.24 + 0.06 * sin(t * 0.4), 0.78);
        float dist_g = length((uv - glow_center) * float2(1.0, 1.4));
        float ember = exp(-dist_g * dist_g * 3.8);
        float2 sec_center = float2(0.82, 0.22 + 0.06 * cos(t * 0.35));
        float dist_s = length((uv - sec_center) * float2(1.0, 1.4));
        float halo = exp(-dist_s * dist_s * 4.5);
        col += accent * ember * (0.36 + 0.16 * hover + 0.20 * pulse);
        col += secondary * halo * 0.24;
    }
    else if (mode == 8)
    {
        // Mode 8: Animated Winter Snowfall — multi-layer parallax snow crystals with soft wind sway
        col += secondary * (0.04 + 0.06 * (1.0 - uv.y));
        float snow = 0.0;
        for (int layer = 0; layer < 3; layer++)
        {
            float scale = (layer == 0) ? 18.0 : ((layer == 1) ? 26.0 : 38.0);
            float speed = (layer == 0) ? 26.0 : ((layer == 1) ? 18.0 : 12.0);
            float drift = sin(t * (0.65 + layer * 0.22) + (float)layer * 2.1) * (6.0 + layer * 3.0);
            float2 sp = (px - u_body.xy) + float2(drift + (float)layer * 17.0, -t * speed);
            float2 cell = floor(sp / scale);
            float rnd = hash12(cell + float2((float)layer * 13.7, 3.1));
            if (rnd > 0.72)
            {
                float2 jitter = float2(hash12(cell * 1.9 + 5.0), hash12(cell * 2.7 + 11.0)) * 0.56 + 0.22;
                float2 local_p = frac(sp / scale) - jitter;
                float d_flake = length(local_p * scale);
                float r_flake = (layer == 0) ? 2.1 : ((layer == 1) ? 1.5 : 1.05);
                float crystal = smoothstep(r_flake + 1.1, r_flake * 0.35, d_flake);
                float gleam = 0.72 + 0.28 * sin(t * 2.5 + rnd * 30.0);
                float layer_w = (layer == 0) ? 0.65 : ((layer == 1) ? 0.45 : 0.28);
                snow += crystal * gleam * layer_w;
            }
        }
        col += lerp(accent, float3(0.96, 0.99, 1.0), 0.75) * snow;
    }
    else
    {
        // Mode 7: Mica Frosted / Pitch Dark — pure black pitch-dark stays dead black with crisp edge
        bool pitch_black = (dot(u_bottom_color.rgb, float3(1.0, 1.0, 1.0)) < 0.01 && !light);
        if (!pitch_black)
        {
            float satin = exp(-pow((uv.x * 0.75 + uv.y * 0.45) - 0.48, 2.0) * 16.0);
            float frost = (hash12(px + floor(t * 0.0)) - 0.5) * (light ? 0.025 : 0.032);
            col += (light ? float3(1.0, 1.0, 1.0) : accent) * satin * (light ? 0.18 : 0.12);
            col += frost;
        }
    }

    // Subtle interactive accent wash (restrained on Liquid Glass and Pitch Dark so blacks stay pure)
    bool is_pitch = (mode == 7 && dot(u_bottom_color.rgb, float3(1.0, 1.0, 1.0)) < 0.01 && !light);
    float radial_bloom = exp(-length((uv - float2(0.18, 0.20)) * float2(1.1, 1.6)) * 2.2);
    float wash_strength = is_pitch ? (0.01 + 0.03 * hover) : ((mode == 0) ? (0.02 + 0.07 * hover + 0.06 * pulse) : (0.10 + 0.14 * hover + 0.12 * pulse));
    col += accent * radial_bloom * wash_strength;

    // Top-edge inset highlight: inset 0 1px 0 rgba(255,255,255,.25)
    float inset_top = exp(-pow(abs(max(-d, 0.0) - 1.0), 2.0) * 1.4) * saturate(1.0 - uv.y * 3.2);
    float catch_t = abs(uv.y - 0.022) * 28.0;
    float top_catch = exp(-(catch_t * catch_t)) * smoothstep(0.0, 0.16, uv.x) * smoothstep(1.0, 0.84, uv.x);
    col += float3(1.0, 1.0, 1.0) * (top_catch * (light ? 0.55 : 0.26) + inset_top * (mode == 0 ? 0.26 : 0.10));

    // Crisp outer glass bezel stroke (1px rgba(255,255,255,.18) on Liquid Glass)
    float3 base_border = (mode == 0 && !light) ? float3(0.88, 0.91, 0.98) * 0.34 : u_border_color.rgb;
    float border_accent_mix = (mode == 0) ? (0.08 + 0.28 * hover + 0.20 * pulse) : (0.18 + 0.35 * hover + 0.25 * pulse);
    float3 stroke_col = lerp(base_border, accent, border_accent_mix);
    col = lerp(col, stroke_col, border_stroke * (light ? 0.65 : (mode == 0 ? 0.78 : 0.78)));

    // Dither slightly to eliminate 8-bit gradient banding
    col += (hash12(px) - 0.5) * (1.0 / 255.0);
    col = saturate(col);

    float body_a = saturate(u_flags.y + 0.04 * hover) * body_mask;
    float final_a = saturate(body_a + shadow_alpha);

    // Blend premultiplied shadow (black) + premultiplied body color cleanly
    float3 out_rgb = col * body_a;
    return float4(out_rgb, final_a);
}
