cbuffer Frame : register(b0) {
    float4 crop;    // part of the picture this monitor shows: x, y, w, h in 0..1
    float4 place;   // this monitor in the room, in mm from the top left of all monitors: x, y, w, h
    float2 canvas;  // all monitors together, in mm
    float time;     // seconds
    uint effect;
    float2 used;    // part of a decoded texture that holds picture (decoders pad it)
    uint full_range;
    uint bt601;
};

Texture2D image : register(t0);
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

float4 ps_image(V v) : SV_Target {
    return float4(image.Sample(smp, crop.xy + v.uv * crop.zw).rgb, 1);
}

float4 ps_video(V v) : SV_Target {
    float2 uv = (crop.xy + v.uv * crop.zw) * used;
    float y = luma.SampleLevel(smp, float3(uv, 0), 0).r;
    float2 c = chroma.SampleLevel(smp, float3(uv, 0), 0).rg - 128.0 / 255.0;
    if (!full_range) {
        y = (y - 16.0 / 255.0) * (255.0 / 219.0);
        c *= 255.0 / 224.0;
    }
    float3 rgb = bt601
        ? float3(y + 1.402 * c.y, y - 0.344136 * c.x - 0.714136 * c.y, y + 1.772 * c.x)
        : float3(y + 1.5748 * c.y, y - 0.187324 * c.x - 0.468124 * c.y, y + 1.8556 * c.x);
    return float4(saturate(rgb), 1);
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
    col += stars(mm, 14, 0.25) * 0.5 * (1 - h);
    for (int i = 0; i < 3; i++) {
        float x = mm.x / 260 + i * 3.1;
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
    float n = fbm(mm / 190 + time * 0.004);
    col += pow(n, 2.2) * lerp(float3(0.22, 0.10, 0.42), float3(0.04, 0.26, 0.40), smoothstep(0.3, 0.65, fbm(mm / 260 + 5))) * 1.4;
    [unroll] for (int i = 0; i < 3; i++)
        col += stars(mm + float2(time * (0.5 + i * 0.9), 0) + i * 91, 6 + i * 7, 0.4) * (0.5 + 0.35 * i);
    return col;
}

float3 rain(float2 mm) {
    float h = mm.y / canvas.y;
    float3 col = lerp(float3(0.02, 0.035, 0.06), float3(0.05, 0.075, 0.1), h);
    col += pow(fbm(mm / 150 + time * 0.01), 2) * float3(0.16, 0.20, 0.26);
    [unroll] for (int i = 0; i < 3; i++) {
        float width = 3.5 + i * 2, len = 75 + i * 35;
        float2 p = float2(mm.x + mm.y * 0.06, mm.y);
        float lane = floor(p.x / width), r = hash(float2(lane, i + 1.7));
        float y = p.y / len - time * (2.4 + r * 1.6 + i) + r * 31;
        float lit = step(0.72, hash(float2(lane, floor(y) + i * 13)));
        float across = abs(frac(p.x / width) - 0.5) * width;
        float tail = pow(frac(y), 6) * step(frac(y), 0.985);
        col += lit * tail * smoothstep(0.35, 0.0, across) * float3(0.45, 0.58, 0.72) * (0.35 + 0.2 * i);
    }
    return col;
}

float4 ps_effect(V v) : SV_Target {
    float2 mm = place.xy + v.uv * place.zw;
    float3 col = effect == 0 ? aurora(mm) : effect == 1 ? starfield(mm) : rain(mm);
    // Dither, so dark gradients don't band.
    col += (hash(v.pos.xy + 0.5) - 0.5) / 255;
    return float4(saturate(col), 1);
}
