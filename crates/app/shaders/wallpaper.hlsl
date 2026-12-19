cbuffer Frame : register(b0) {
    float4 crop;    // part of the picture this monitor shows: x, y, w, h in 0..1
    float4 place;   // this monitor in the room, in mm from the top left of all monitors: x, y, w, h
    float2 canvas;  // all monitors together, in mm
    float time;     // seconds
    uint effect;
    float2 used;    // part of a decoded texture that holds picture (decoders pad it)
    uint full_range;
    uint bt601;
    float3 eye;     // the viewer, in mm from the top left of all monitors; z towards them
    uint has_depth;
    float3 home;    // the viewer when nothing is followed
    float pad;
    float4 slack;   // xy: spare picture on each side, 0..1 of it
    float4 glass[3]; // from a point of this monitor to the point of the flat wall seen through it
    float4 look[3]; // this monitor's red, green and blue, from the picture's and 1
};

Texture2D image : register(t0);
Texture2D depth_map : register(t1);
Texture2DArray luma : register(t0);
Texture2DArray chroma : register(t1);
SamplerState smp : register(s0);

struct V { float4 pos : SV_Position; float2 uv : TEXCOORD; };

V vs_main(uint id : SV_VertexID) {
    V v;
    v.uv = float2((id << 1) & 2, id & 2);
    v.pos = float4(v.uv * float2(2, -2) + float2(-1, 1), 0, 1);
    return v;
}

// What is seen through a point of this monitor, which may be turned.
float2 through_glass(float2 uv) {
    float3 p = float3(uv, 1);
    return float2(dot(glass[0].xyz, p), dot(glass[1].xyz, p)) / dot(glass[2].xyz, p);
}

float4 looked(float3 c) {
    float4 p = float4(saturate(c), 1);
    return float4(dot(look[0], p), dot(look[1], p), dot(look[2], p), 1);
}

// How far things `d` mm behind the glass slide, in mm, for where the viewer is now. Nothing at home.
float2 slide(float d) {
    return (home.xy - eye.xy) * d / (home.z + d);
}

// The same in parts of the picture, easing to a stop before its edge shows.
float2 picture_slide(float d) {
    float2 by = slide(d) * crop.zw / place.zw;
    return slack.xy > 0 ? slack.xy * tanh(by / max(slack.xy, 1e-5)) : 0;
}

// Finds which part of a picture with depth is seen through `uv`: white stays put, black moves by `far`.
float2 through_depth(float2 uv, float2 far) {
    const int steps = 24;
    float2 at = uv;
    float before = 1, gap_before = 0;
    for (int i = 0; i <= steps; i++) {
        float near = 1 - i / (float)steps;
        float2 here = uv + far * (1 - near);
        float gap = depth_map.SampleLevel(smp, here, 0).r - near;
        if (gap >= 0) {
            // Between this step and the one before, where the two heights meet.
            float t = i == 0 ? 0 : gap / max(gap - gap_before, 1e-4);
            return uv + far * (1 - lerp(near, before, t));
        }
        before = near;
        gap_before = gap;
        at = here;
    }
    return at;
}

float4 ps_image(V v) : SV_Target {
    float2 uv = crop.xy + through_glass(v.uv) * crop.zw, by = picture_slide(has_depth ? 400 : 150);
    return looked(image.SampleGrad(smp, has_depth ? through_depth(uv, by) : uv + by, ddx(uv), ddy(uv)).rgb);
}

float4 ps_video(V v) : SV_Target {
    float2 uv = (crop.xy + through_glass(v.uv) * crop.zw + picture_slide(150)) * used;
    float y = luma.SampleLevel(smp, float3(uv, 0), 0).r;
    float2 c = chroma.SampleLevel(smp, float3(uv, 0), 0).rg - 128.0 / 255.0;
    if (!full_range) {
        y = (y - 16.0 / 255.0) * (255.0 / 219.0);
        c *= 255.0 / 224.0;
    }
    float3 rgb = bt601
        ? float3(y + 1.402 * c.y, y - 0.344136 * c.x - 0.714136 * c.y, y + 1.772 * c.x)
        : float3(y + 1.5748 * c.y, y - 0.187324 * c.x - 0.468124 * c.y, y + 1.8556 * c.x);
    return looked(rgb);
}

// Integer hash: float ones round differently for neighbouring cells, which shows as seams.
float hash(float2 p) {
    uint2 q = uint2(int2(floor(p * 16))) * uint2(1597334673u, 3812015801u);
    uint n = (q.x ^ q.y) * 1597334673u;
    n ^= n >> 15;
    return ((n * 2246822519u) >> 8) / 16777216.0;
}

float noise(float2 p) {
    float2 i = floor(p), f = frac(p);
    f = f * f * (3 - 2 * f);
    return lerp(lerp(hash(i), hash(i + float2(1, 0)), f.x),
                lerp(hash(i + float2(0, 1)), hash(i + float2(1, 1)), f.x), f.y);
}

float fbm(float2 p) {
    float sum = 0, amp = 0.5;
    for (int i = 0; i < 4; i++) { sum += amp * noise(p); p = p * 2.03 + 17.1; amp *= 0.5; }
    return sum;
}

float3 stars(float2 mm, float cell, float density) {
    float size = 0.3 + 0.5 * pow(hash(floor(mm / cell) + 11.3), 4);
    float2 g = mm / cell, id = floor(g);
    float r = hash(id);
    float2 at = 0.2 + 0.6 * float2(hash(id + 7.1), hash(id + 3.7));
    float d = length(frac(g) - at) * cell;
    float twinkle = 0.65 + 0.35 * sin(time * (0.6 + r * 2) + r * 40);
    return step(1 - density, r) * smoothstep(size, size * 0.15, d) * twinkle * lerp(float3(0.7, 0.8, 1), float3(1, 0.93, 0.8), hash(id + 1.3));
}

float3 aurora(float2 mm) {
    float h = mm.y / canvas.y;
    float3 col = lerp(float3(0.008, 0.014, 0.04), float3(0.015, 0.05, 0.075), h);
    col += stars(mm + slide(2000), 14, 0.25) * 0.5 * (1 - h);
    for (int i = 0; i < 3; i++) {
        float x = (mm.x + slide(500 - 130 * i).x) / 260 + i * 3.1;
        float base = 0.42 + 0.13 * i + 0.16 * (fbm(float2(x * 0.7, time * 0.03 + i * 9)) - 0.5) * 2;
        float up = base - h;
        float curtain = smoothstep(-0.025, 0.02, up) * exp(-max(up, 0) * (4.5 + i));
        float rays = 0.45 + 0.75 * noise(float2(x * 9 + fbm(float2(x * 2, time * 0.05)) * 3, time * 0.12 + i));
        col += curtain * rays * lerp(float3(0.08, 0.75, 0.45), float3(0.38, 0.2, 0.75), saturate(up * 2.6 + i * 0.12)) * 0.5;
    }
    return col;
}

float3 starfield(float2 mm) {
    float3 col = float3(0.004, 0.005, 0.014);
    float2 cloud = mm + slide(3000);
    float n = fbm(cloud / 190 + time * 0.004);
    col += pow(n, 2.2) * lerp(float3(0.22, 0.10, 0.42), float3(0.04, 0.26, 0.40), smoothstep(0.3, 0.65, fbm(cloud / 260 + 5))) * 1.4;
    [unroll] for (int i = 0; i < 3; i++)
        col += stars(mm + slide(1200 >> (i * 2)) + float2(time * (0.5 + i * 0.9), 0) + i * 91, 6 + i * 7, 0.4) * (0.5 + 0.35 * i);
    return col;
}

float3 rain(float2 mm) {
    float h = mm.y / canvas.y;
    float3 col = lerp(float3(0.02, 0.035, 0.06), float3(0.05, 0.075, 0.1), h);
    col += pow(fbm((mm + slide(2000)) / 150 + time * 0.01), 2) * float3(0.16, 0.20, 0.26);
    [unroll] for (int i = 0; i < 3; i++) {
        float width = 3.5 + i * 2, len = 75 + i * 35;
        float2 q = mm + slide(700 >> (i * 2)), p = float2(q.x + q.y * 0.06, q.y);
        float lane = floor(p.x / width), r = hash(float2(lane, i + 1.7));
        float y = p.y / len - time * (2.4 + r * 1.6 + i) + r * 31;
        float lit = step(0.72, hash(float2(lane, floor(y) + i * 13)));
        float across = abs(frac(p.x / width) - 0.5) * width;
        float tail = pow(frac(y), 6) * step(frac(y), 0.985);
        col += lit * tail * smoothstep(0.35, 0.0, across) * float3(0.45, 0.58, 0.72) * (0.35 + 0.2 * i);
    }
    return col;
}

// A room exactly as wide and high as all monitors together, seen through them.
float3 room(float2 mm) {
    float3 size = float3(canvas, max(canvas.x, canvas.y) * 1.1);
    float3 from = eye, dir = normalize(float3(mm, 0) - eye);
    // Into the box from its open front: the nearest of the five walls ahead.
    float3 inv = 1 / (abs(dir) < 1e-5 ? 1e-5 : dir);
    float3 t = max((float3(0, 0, -size.z) - from) * inv, (float3(size.xy, 1e6) - from) * inv);
    float hit = min(t.x, min(t.y, t.z));
    float3 p = from + dir * hit;
    float2 on = hit == t.x ? p.zy : hit == t.y ? p.xz : p.xy;
    float3 n = hit == t.x ? float3(-sign(dir.x), 0, 0) : hit == t.y ? float3(0, -sign(dir.y), 0) : float3(0, 0, 1);

    float cell = min(size.x, size.y) / 8;
    float2 g = on / cell, w = fwidth(g);
    float2 off = abs(frac(g - 0.5) - 0.5);
    // Where two walls meet the derivative jumps; a wide guess there would smear the line.
    w = min(w, 0.08);
    float2 l = 1 - smoothstep(w * 0.6, w * 1.6, off);
    float lines = max(l.x, l.y);

    float deep = saturate(-p.z / size.z);
    float3 lamp = float3(size.x * (0.5 + 0.25 * sin(time * 0.15)), size.y * 0.12, -size.z * 0.45);
    float3 to_lamp = lamp - p;
    float lit = saturate(dot(n, normalize(to_lamp))) / (1 + dot(to_lamp, to_lamp) / (size.y * size.y * 1.6));
    float3 wall = float3(0.012, 0.018, 0.035) + float3(0.10, 0.14, 0.24) * lit;
    float3 col = wall + lines * lerp(float3(0.10, 0.34, 0.75), float3(0.36, 0.16, 0.62), deep) * (0.25 + 0.75 * lit) * lerp(1, 0.55, deep);

    [unroll] for (int i = 0; i < 5; i++) {
        float r = min(size.x, size.y) * (0.055 + 0.03 * hash(float2(i, 2.3)));
        float3 c = float3(size.x * (0.14 + 0.18 * i), size.y * (0.5 + 0.24 * sin(time * (0.22 + 0.05 * i) + i * 2.1)),
                          -size.z * (0.12 + 0.75 * frac(i * 0.618 + 0.15)));
        float3 tint = 0.5 + 0.5 * cos(6.283 * (i * 0.17 + float3(0.95, 0.62, 0.45)));
        // A soft shadow on whichever wall is behind it, as if lit from the front.
        float3 under = p - c; under -= n * dot(under, n);
        col *= 1 - 0.55 * smoothstep(r * 1.7, r * 0.3, length(under)) * exp(-abs(dot(p - c, n)) / (r * 5));
        float along = dot(c - from, dir);
        float miss = length(from + dir * along - c);
        float edge = fwidth(miss);
        float cover = 1 - smoothstep(r - edge, r + edge * 0.5, miss);
        if (cover > 0 && along < hit) {
            float3 q = from + dir * (along - sqrt(max(r * r - miss * miss, 0)));
            float3 m = normalize(q - c), h = normalize(normalize(lamp - q) - dir);
            float rim = pow(1 - saturate(dot(m, -dir)), 3);
            float3 ball = tint * (0.10 + 0.75 * saturate(dot(m, normalize(lamp - q))) + 0.22 * saturate(dot(m, float3(0, -0.4, 0.9))))
                        + pow(saturate(dot(m, h)), 60) * 0.7 + rim * float3(0.15, 0.3, 0.6);
            col = lerp(col, ball * lerp(1, 0.6, saturate(-c.z / size.z)), cover);
            hit = lerp(hit, along, step(0.5, cover)); // nearer balls cover this one
        }
    }
    return col;
}

float4 ps_effect(V v) : SV_Target {
    float2 mm = place.xy + through_glass(v.uv) * place.zw;
    // Real branches: `?:` would work out all four for every pixel.
    float3 col;
    [branch] if (effect == 0) col = aurora(mm);
    else [branch] if (effect == 1) col = starfield(mm);
    else [branch] if (effect == 2) col = rain(mm);
    else col = room(mm);
    // Dither, so dark gradients don't band.
    float4 c = looked(col);
    c.rgb += (hash(v.pos.xy + 0.5) - 0.5) / 255;
    return c;
}
