// One layer of a Wallpaper Engine scene, with its effects, drawn in a single pass.
//
// Effects either move the point that is looked at or change the colour found there. Going through them
// backwards finds the point, then forwards finds the colour, so no picture in between is ever stored.

#define SCROLL 1
#define SWAY 2
#define WAVES 3
#define RIPPLE 4
#define SHAKE 5
#define FLOW 6
#define SPIN 7
#define PERSPECTIVE 8
#define DEPTH 9
#define PULSE 16
#define OPACITY 17
#define TINT 18

struct Op { uint kind; uint mode; float2 used; float4 a; float4 b; float4 c; float4 d; };

cbuffer Layer : register(b0) {
    float4 corners[4];  // xyw on this screen, -1..1 once divided by w: top left, top right, bottom left, bottom right
    float2 at;          // where in the texture the picture starts
    uint count;
    uint blend;
    float4 axes;        // the picture's right and down in the texture
    float4 tint;
    uint from_behind;   // the picture is what has been drawn so far
    uint grey;          // the texture is brightness and alpha (1), or brightness (2)
    float2 flow;        // 1 and how far between its two halves, when the layer has a flow
    Op ops[8];
};

Texture2D image : register(t0);
Texture2D behind : register(t1);
Texture2D masks[8] : register(t2);
Texture2D ripples : register(t10);
Texture2D depth_map : register(t11);
SamplerState smp : register(s0);
SamplerState tiled : register(s1);

struct V { float4 pos : SV_Position; float2 uv : TEXCOORD; };

V vs_layer(uint id : SV_VertexID) {
    uint at = id < 3 ? id : 6 - id; // two triangles: 0 1 2, 3 2 1
    V v;
    v.uv = float2(at & 1, at >> 1);
    v.pos = float4(corners[at].xy, 0, corners[at].w);
    return v;
}

float2 turn(float2 v, float r) {
    float s = sin(r), c = cos(r);
    return float2(v.x * c - v.y * s, v.x * s + v.y * c);
}

float hash(float2 p) {
    uint2 q = uint2(int2(floor(p))) * uint2(1597334673u, 3812015801u);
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

float4 signed_pow(float4 v, float p) { return pow(abs(v) + 1e-6, p) * sign(v); }

// White stays put, black moves by `far`.
float2 through_depth(float2 uv, float2 used, float2 far) {
    const int steps = 24;
    float before = 1, gap_before = 0;
    for (int i = 0; i <= steps; i++) {
        float near = 1 - i / (float)steps;
        float gap = depth_map.SampleLevel(smp, (uv + far * (1 - near)) * used, 0).r - near;
        if (gap >= 0) {
            float t = i == 0 ? 0 : gap / max(gap - gap_before, 1e-4);
            return uv + far * (1 - lerp(near, before, t));
        }
        before = near;
        gap_before = gap;
    }
    return uv + far;
}

// Where an effect's result at `uv` comes from. `seen` drops to 0 outside the picture.
float2 bend(Op o, float4 mask, float2 uv, uint half, inout float seen) {
    float2 flow_to = (mask.xy - 0.498) * 2;
    switch (o.kind) {
    case SCROLL:
        return frac((uv + o.a.xy) * o.a.zw);
    case SWAY: {
        float2 along = turn(uv, o.d.z);
        float phase = (noise(uv * o.a.y) * 6.2832 + along.x * 10 + along.y * 5) * o.a.z;
        float4 s = signed_pow(sin(phase + o.b), o.a.w), c = signed_pow(sin(phase + o.c), o.a.w);
        return uv + o.d.xy * float2(dot(s, 1), dot(c, 1)) * o.a.x * mask.r;
    }
    case WAVES: {
        float wave = signed_pow(sin(o.a.z + dot(uv, o.b.xy) * o.a.x), o.a.w).x;
        return uv + wave * float2(o.b.y, -o.b.x) * o.a.y * mask.r;
    }
    case RIPPLE: {
        float3 n = ripples.SampleLevel(tiled, uv * o.b.xy + o.a.xy, 0).xyz * 2 - 1;
        n.xy += ripples.SampleLevel(tiled, uv * 1.333 * o.b.xy + o.a.zw, 0).xy * 2 - 1;
        return uv + normalize(n + float3(0, 0, 1e-4)).xy * o.b.z * mask.r;
    }
    case SHAKE:
        return uv + flow_to * o.a.x;
    case FLOW:
        return uv + flow_to * (half ? o.a.y : o.a.x);
    case SPIN: {
        float2 p = (uv - o.a.yz) * float2(o.a.w, 1);
        if (length(p) > o.b.x || mask.r < 0.5) return uv;
        p = turn(p, o.c.x) * float2(o.b.y, 1);
        p = turn(turn(p, o.a.x) / float2(o.b.y, 1), -o.c.x);
        return p / float2(o.a.w, 1) + o.a.yz;
    }
    case PERSPECTIVE: {
        float3 p = float3(dot(o.a.xyz, float3(uv, 1)), dot(o.b.xyz, float3(uv, 1)), dot(o.c.xyz, float3(uv, 1)));
        p.xy /= abs(p.z) < 1e-6 ? 1e-6 : p.z;
        seen *= p.z > 0 && all(abs(p.xy - 0.5) <= 0.5);
        return p.xy;
    }
    case DEPTH:
        return through_depth(uv, o.used, o.a.xy);
    }
    return uv;
}

float3 hsl(float3 c) {
    float hi = max(c.r, max(c.g, c.b)), lo = min(c.r, min(c.g, c.b)), d = hi - lo, l = (hi + lo) / 2;
    if (d < 1e-5) return float3(0, 0, l);
    float h = hi == c.r ? (c.g - c.b) / d : hi == c.g ? 2 + (c.b - c.r) / d : 4 + (c.r - c.g) / d;
    return float3(frac(h / 6), d / (1 - abs(2 * l - 1) + 1e-5), l);
}

float3 rgb(float3 c) {
    float3 hue = saturate(abs(frac(c.x + float3(0, 2, 1) / 3) * 6 - 3) - 1);
    return (hue - 0.5) * (1 - abs(2 * c.z - 1)) * c.y + c.z;
}

float3 burn(float3 a, float3 b) { return b <= 0 ? 0 : max(1 - (1 - a) / max(b, 1e-4), 0); }
float3 dodge(float3 a, float3 b) { return b >= 1 ? 1 : min(a / max(1 - b, 1e-4), 1); }
float3 reflect_on(float3 a, float3 b) { return b >= 1 ? 1 : min(a * a / max(1 - b, 1e-4), 1); }
float3 overlay(float3 a, float3 b) { return a < 0.5 ? 2 * a * b : 1 - 2 * (1 - a) * (1 - b); }
float3 vivid(float3 a, float3 b) { return b < 0.5 ? burn(a, 2 * b) : dodge(a, 2 * b - 1); }

// The usual blend modes of paint programs, under Wallpaper Engine's numbers. `b` goes over `a`.
float3 blended(uint mode, float3 a, float3 b, float much) {
    float3 to = b;
    switch (mode) {
    case 1: case 5: to = min(a, b); break;
    case 2: to = a * b; break;
    case 3: to = burn(a, b); break;
    case 4: case 20: to = max(a + b - 1, 0); break;
    case 6: case 10: to = max(a, b); break;
    case 7: to = 1 - (1 - a) * (1 - b); break;
    case 8: to = dodge(a, b); break;
    case 9: to = min(a + b, 1); break;
    case 11: to = overlay(a, b); break;
    case 12: to = b < 0.5 ? 2 * a * b + a * a * (1 - 2 * b) : sqrt(abs(a)) * (2 * b - 1) + 2 * a * (1 - b); break;
    case 13: to = overlay(b, a); break;
    case 14: to = vivid(a, b); break;
    case 15: to = saturate(a + 2 * b - 1); break;
    case 16: to = b < 0.5 ? min(a, 2 * b) : max(a, 2 * b - 1); break;
    case 17: to = vivid(a, b) < 0.5 ? 0 : 1; break;
    case 18: to = abs(a - b); break;
    case 19: to = a + b - 2 * a * b; break;
    case 21: to = reflect_on(a, b); break;
    case 22: to = reflect_on(b, a); break;
    case 23: to = min(a, b) - max(a, b) + 1; break;
    case 24: to = (a + b) / 2; break;
    case 25: to = 1 - abs(1 - a - b); break;
    case 26: to = rgb(float3(hsl(b).x, hsl(a).yz)); break;
    case 27: to = rgb(float3(hsl(a).x, hsl(b).y, hsl(a).z)); break;
    case 28: to = rgb(float3(hsl(b).xy, hsl(a).z)); break;
    case 29: to = rgb(float3(hsl(a).xy, hsl(b).z)); break;
    case 30: to = max(a.r, max(a.g, a.b)) * b; break;
    case 31: return a + b * much;
    case 32: to = a + a * b; break;
    }
    return lerp(a, to, much);
}

float4 coloured(Op o, float mask, float4 c) {
    switch (o.kind) {
    case PULSE: {
        float4 to = c;
        if (o.a.y) to.rgb = max(blended(o.mode, c.rgb * o.b.rgb, c.rgb * o.c.rgb, o.a.x), 0);
        if (o.a.z) to.a *= o.a.x;
        return lerp(c, to, mask);
    }
    case OPACITY:
        return float4(c.rgb, c.a * o.a.x * mask);
    case TINT:
        return float4(blended(o.mode, c.rgb, o.b.rgb, o.a.x * mask), c.a);
    }
    return c;
}

float4 look(float2 uv, uint half) {
    float masked[8];
    float seen = 1;
    int i;
    [unroll] for (i = 7; i >= 0; i--) {
        masked[i] = 1;
        if (i < (int)count) {
            float4 mask = masks[i].SampleLevel(smp, saturate(uv) * ops[i].used, 0);
            masked[i] = mask.r;
            uv = bend(ops[i], mask, uv, half, seen);
        }
    }
    uv = saturate(uv);
    float4 c;
    if (from_behind) {
        float4 p = corners[0] + uv.x * (corners[1] - corners[0]) + uv.y * (corners[2] - corners[0]);
        c = float4(behind.SampleLevel(smp, p.xy / p.w * float2(0.5, -0.5) + 0.5, 0).rgb, 1);
    } else {
        c = image.SampleLevel(smp, at + uv.x * axes.xy + uv.y * axes.zw, 0);
        c = grey == 1 ? c.rrrg : grey == 2 ? float4(c.rrr, 1) : c;
    }
    c.a *= seen;
    for (i = 0; i < (int)count; i++)
        c = coloured(ops[i], masked[i], c);
    return c;
}

float4 ps_layer(V v) : SV_Target {
    float4 c = look(v.uv, 0);
    if (flow.x) c = lerp(c, look(v.uv, 1), flow.y);
    c *= tint;
    if (blend) c.rgb = blended(blend, behind.Load(int3(v.pos.xy, 0)).rgb, c.rgb, 1);
    return saturate(c);
}
