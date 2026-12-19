// Built-in effects. Each is a function from a point of the wall, in mm, to a colour, and is compiled by itself.
// Sizes follow the height of all monitors together where they make the composition, and mm where they are detail.

#define S canvas.y
#define FOCUS slack.zw
// How much there is of it: 1 as designed, up to 2.
#define MUCH (amount * 2)

// Integer hash: float ones round differently for neighbouring cells, which shows as seams.
uint mix(uint n) {
    n *= 1597334673u;
    n ^= n >> 15;
    return (n * 2246822519u) >> 8;
}

float hash(float2 p) {
    uint2 q = uint2(int2(floor(p * 16))) * uint2(1597334673u, 3812015801u);
    return mix(q.x ^ q.y) / 16777216.0;
}

// Two at once.
float2 hash2(float2 p) {
    uint2 q = uint2(int2(floor(p * 16))) * uint2(1597334673u, 3812015801u);
    return float2(mix(q.x ^ q.y), mix(q.x ^ q.y ^ 0x9E3779B9u)) / 16777216.0;
}

float noise(float2 p) {
    float2 i = floor(p), f = p - i;
    f = f * f * (3 - 2 * f);
    uint2 a = uint2(int2(i)) * uint2(1597334673u, 3812015801u), b = a + uint2(1597334673u, 3812015801u);
    uint4 n = uint4(a.x ^ a.y, b.x ^ a.y, a.x ^ b.y, b.x ^ b.y) * 1597334673u;
    n ^= n >> 15;
    float4 v = float4((n * 2246822519u) >> 8) / 16777216.0;
    v.xy = lerp(v.xy, v.zw, f.y);
    return lerp(v.x, v.y, f.x);
}

float fbm(float2 p, int octaves) {
    float sum = 0, amp = 0.5;
    [unroll] for (int i = 0; i < octaves; i++) {
        sum += amp * noise(p);
        p = float2(1.62 * p.x + 1.22 * p.y, 1.62 * p.y - 1.22 * p.x) + 17.1; // turned, so no grid shows
        amp *= 0.5;
    }
    return sum;
}

float2 turn(float2 p, float by) {
    float s = sin(by), c = cos(by);
    return float2(c * p.x - s * p.y, s * p.x + c * p.y);
}

float square(float x) { return x * x; }

// One star at most in each cell.
float3 stars(float2 mm, float cell, float density) {
    float2 g = mm / cell, id = floor(g), r = hash2(id);
    [branch] if (r.x > density) return 0;
    float2 at = 0.2 + 0.6 * hash2(id + 7.5);
    float big = r.y * r.y * r.y * r.y, size = 0.26 + 0.5 * big, d = length(frac(g) - at) * cell;
    float twinkle = 0.7 + 0.3 * sin(time * (0.6 + r.y * 2) + r.x * 400);
    float light = smoothstep(size, size * 0.1, d) + 0.22 * big * exp(-d * 1.1);
    return light * twinkle * (0.35 + 0.75 * r.y) * lerp(float3(0.65, 0.78, 1), float3(1, 0.88, 0.72), frac(r.x * 91));
}

// The profile of a forest of firs: how far a point is inside it, in mm. `y` is the height above its ground. None stand
// within `clear.y` of `clear.x`.
float firs(float x, float y, float cell, float seed, float2 clear) {
    float inside = -1e3;
    [unroll] for (int i = 0; i < 2; i++) {
        float g = x / cell + i * 0.5 + seed, id = floor(g);
        float2 r = hash2(float2(id, seed + i * 5));
        float middle = 0.5 + (r.y - 0.5) * 0.3;
        if (abs((id + middle - i * 0.5 - seed) * cell - clear.x) < clear.y) continue;
        float tall = cell * (1.3 + 1.5 * r.x), up = y / tall;
        // Branches: a saw that widens downwards.
        float wide = cell * 0.30 * (1 - up) * (0.62 + 0.38 * (1 - frac(up * (6 + 3 * r.y))));
        inside = max(inside, up > 1 ? -1e3 : wide - abs(frac(g) - middle) * cell);
    }
    return inside;
}

// Northern lights over mountains and a still lake.
float3 aurora(float2 mm) {
    float shore = S * 0.7, below = mm.y - shore;
    bool water = below > 0;
    float2 p = mm;
    if (water) {
        // The sky again, upside down and broken up by ripples that grow towards the viewer.
        float deep = below / S;
        float n = noise(float2(mm.x / (S * (0.05 + deep * 0.12)), below / (S * (0.003 + deep * 0.035)) - time * 0.35)) - 0.5;
        p = float2(mm.x + n * S * 0.04 * deep, shore - below * 1.15 + n * S * (0.004 + deep * 0.14));
    }
    float h = p.y / S;
    float3 col = lerp(float3(0.006, 0.010, 0.035), float3(0.012, 0.055, 0.085), smoothstep(0, 0.75, h));
    if (!water) col += stars(mm + slide(2000), 9, 0.4) * smoothstep(0.7, 0.2, h);
    [unroll] for (int i = 0; i < 3; i++) {
        float x = (p.x + slide(1500 - 300 * i).x) / S * 2.2 + i * 3.1;
        float sway = fbm(float2(x * 0.55, time * 0.025 + i * 9), 2) - 0.375;
        float base = 0.40 + 0.09 * i + 0.42 * sway;
        float up = base - h;
        [branch] if (up > -0.06) {
            // Folds: rays stand closer together where the curtain turns.
            float along = x * 7 + sway * 16;
            float rays = 0.30 + 0.5 * noise(float2(along, time * 0.10 + i)) + 0.45 * noise(float2(along * 4.3, time * 0.21 + i * 5));
            float tall = 3.2 + i + 2.2 * noise(float2(x * 1.7, time * 0.05 + 40));
            float curtain = smoothstep(-0.05, 0.025, up) * exp(-max(up, 0) * tall * lerp(1.6, 0.8, amount));
            float3 tint = lerp(float3(0.10, 0.85, 0.48), float3(0.42, 0.16, 0.80), smoothstep(0.02, 0.36, up + 0.05 * i));
            tint = lerp(float3(0.55, 0.45, 0.50), tint, smoothstep(-0.05, 0.02, up)); // a pale lower hem
            col += curtain * rays * rays * tint * (0.85 - 0.14 * i) * MUCH;
        }
    }
    // Two ranges of mountains, the near one with trees.
    float x = (p.x + slide(900).x) / S, up = (shore - p.y) / S;
    float edge = fwidth(mm.y) / S;
    float far = 0.020 + 0.14 * fbm(float2(x * 2.1 + 3, 1.5), 4);
    col = lerp(col, lerp(float3(0.010, 0.036, 0.060), float3(0.016, 0.072, 0.088), smoothstep(far, 0, up)), smoothstep(edge, -edge, up - far));
    x = (p.x + slide(500).x) / S;
    float near = 0.006 + 0.034 * noise(float2(x * 3.3, 7)) + 0.012 * noise(float2(x * 75, 3)) + 0.006 * noise(float2(x * 190, 9));
    col = lerp(col, float3(0.004, 0.012, 0.020), smoothstep(edge, -edge, up - near));
    if (water) {
        float deep = below / S;
        col = col * lerp(0.75, 0.5, saturate(deep * 3)) + float3(0.002, 0.008, 0.014);
        col += float3(0.03, 0.10, 0.10) * exp(-below / (S * 0.006)); // a thread of mist along the shore
    }
    return col;
}

// The Milky Way.
float3 starfield(float2 mm) {
    float2 far = mm + slide(3000) + float2(time * 0.35, 0);
    // Along and across the band.
    float2 q = turn(far - float2(canvas.x * 0.5, S * 0.45), -atan2(S * 0.9, canvas.x)) / S;
    float bend = q.y + 0.05 * sin(q.x * 2.1);
    float clouds = fbm(q * float2(3.2, 5) + 8, 4), fine = fbm(q * float2(9, 16) + 31, 3);
    float band = exp(-square(bend / (0.15 + 0.13 * clouds)));
    float dust = smoothstep(0.40, 0.66, fbm(q * float2(4.5, 11) + 3.7, 4)) * exp(-square((bend + 0.015) / 0.095));
    float glow = band * (0.10 + 1.5 * clouds * clouds + 0.7 * fine * clouds) * (1 - 0.86 * dust);
    float3 col = float3(0.005, 0.008, 0.024) + float3(0.010, 0.018, 0.050) * clouds;
    col += glow * lerp(float3(0.16, 0.24, 0.56), float3(0.78, 0.56, 0.46), saturate(band * band * 1.6 - 0.75 + clouds * 0.9)) * 0.80;
    col += band * band * square(smoothstep(0.42, 0.78, fine)) * float3(0.75, 0.18, 0.40) * 0.55 * (1 - dust);
    float3 dots = stars(far, 2.6, 0.14 * MUCH + 0.7 * band * (1 - dust) * amount) * (0.45 + 0.4 * band);
    [unroll] for (int i = 0; i < 3; i++)
        dots += stars(mm + slide(2200 >> i) + float2(time * (0.5 + i * 0.4), 0) + i * 91, 7 + i * 9, 0.32 * MUCH) * (0.75 + 0.4 * i);
    col += dots;
    // Now and then one falls.
    float turns = time / 11, id = floor(turns), t = (turns - id) * 11;
    float2 r = hash2(float2(id, 4.5)), from = float2(r.x * canvas.x, r.y * S * 0.6);
    float2 dir = normalize(float2(0.5 - r.x < 0 ? -1 : 1, 0.35 + 0.3 * r.y)), to = mm - from;
    float along = dot(to, dir) - t * 420, off = abs(dot(to, float2(-dir.y, dir.x)));
    col += (t < 1.2) * smoothstep(0.7, 0.1, off) * smoothstep(-110, 0, along) * step(along, 0) * smoothstep(1.2, 0.4, t) * float3(0.75, 0.85, 1);
    return col;
}

// City lights out of focus, as seen through the window.
float3 city(float2 mm) {
    float h = mm.y / S;
    float3 col = lerp(float3(0.012, 0.022, 0.048), float3(0.060, 0.044, 0.060), smoothstep(0, 0.9, h));
    // Light that has spread out in the wet air.
    float2 q = (mm + slide(1500)) / S * 2.6;
    col += smoothstep(0.1, 0.7, h) * (square(noise(q + 4)) * float3(0.24, 0.105, 0.035) + square(noise(q * 0.8 + 19)) * float3(0.02, 0.085, 0.15));
    [unroll] for (int i = 0; i < 3; i++) {
        float cell = 58 - i * 13;
        float2 g = (mm + slide(1500 - i * 350) + i * float2(37, 23)) / cell;
        g.x += 0.5 * (int(floor(g.y)) & 1);
        float2 id = floor(g) + i * 40, r = hash2(id), r2 = hash2(id + 3.5);
        float there = (id.y - i * 40 + 0.5) * cell / S; // height of the light, so it isn't cut
        float chance = (0.22 + 0.6 * smoothstep(0.15, 0.62, there)) * lerp(0.35, 1.25, amount);
        float size = 0.20 + 0.19 * r2.x, d = length(frac(g) - lerp(size, 1 - size, r2));
        float disc = smoothstep(size, size - 0.035, d) * (0.62 + 0.38 * smoothstep(size * 0.45, size * 0.96, d));
        float kind = frac(r.y * 17);
        float3 tint = kind < 0.56 ? float3(1, 0.52, 0.17) : kind < 0.66 ? float3(0.95, 0.20, 0.16) : kind < 0.86 ? float3(0.16, 0.55, 0.80) : float3(0.85, 0.74, 0.58);
        col += (r.x < chance) * disc * tint * (0.08 + 0.36 * r.y * r.y) * (0.9 + 0.1 * sin(time * 0.5 + r.x * 60));
    }
    return col;
}

// A drop on the glass: its middle to this point in radii (xy), and how much this point is in it (z).
float3 drop(float2 from, float radius) {
    float d = length(from) / radius;
    return float3(from / radius, smoothstep(1, 0.82, d));
}

float3 rain(float2 mm) {
    float3 on = 0;
    // Drops that sit still, until they dry.
    [unroll] for (int i = 0; i < 2; i++) {
        float cell = 6.5 + i * 7;
        float2 g = mm / cell + i * 31.5;
        g.y += 7 * hash(float2(floor(g.x), 0.5)); // or they would stand in rows
        float2 id = floor(g), r = hash2(id);
        float life = frac(time * 0.018 * (0.6 + r.y) + r.x * 9), size = cell * (0.10 + 0.17 * r.y) * smoothstep(0, 0.1, life) * smoothstep(1, 0.8, life);
        float3 d = drop((frac(g) - 0.3 - 0.4 * hash2(id + 5.5)) * cell * float2(1, 0.88), max(size, 1e-3));
        if (r.x < 0.75 * lerp(0.4, 1.4, amount)) on = d.z > on.z ? d : on;
    }
    // Drops that run down, wiggling, stopping and leaving a trail.
    float trail = 0;
    [unroll] for (int j = 0; j < 2; j++) {
        float wide = 17 + j * 9, tall = 120 + j * 60;
        float lane = floor(mm.x / wide + j * 11.3);
        float2 r = hash2(float2(lane, j * 3.5 + 0.5));
        float y = mm.y / tall - time * (0.030 + 0.035 * r.y) + r.x * 17, row = floor(y);
        float2 q = hash2(float2(lane + j * 64, row));
        [branch] if (q.x < 0.55 * lerp(0.4, 1.5, amount)) {
            float t = time * (0.05 + 0.03 * q.y) + q.x * 30;
            float at = 0.62 + 0.26 * sin(t * 6.28 + 0.7 * sin(t * 12.56)); // where in its row it is now
            float bend = sin(mm.y * 0.09 + q.y * 40) * 0.6 + sin(mm.y * 0.041 + q.x * 70);
            float x = (frac(mm.x / wide + j * 11.3) - 0.5 - (q.y - 0.5) * 0.4) * wide - bend * 1.3;
            float dy = (y - row - at) * tall, size = 1.5 + 1.3 * q.y;
            float3 d = drop(float2(x, dy * (dy < 0 ? 0.62 : 1)), size);
            on = d.z > on.z ? d : on;
            float above = smoothstep(0, 4, -dy) * smoothstep(0, 0.3, y - row);
            trail = max(trail, above * smoothstep(size * 0.8, size * 0.35, abs(x)));
            // Beads left behind in the trail.
            float bead = floor(mm.y / 5.5);
            float b = hash(float2(bead, lane + j * 7));
            d = drop(float2(x - (b - 0.5), (frac(mm.y / 5.5) - 0.5) * 5.5), 0.35 + 0.75 * b);
            d.z *= above;
            on = d.z > on.z ? d : on;
        }
    }
    // A drop is a small lens: it shows a wide piece of the city, upside down.
    float3 col = city(mm - on.xy * on.z * 75) * lerp(1, 1.35, on.z);
    col *= 1 - 0.55 * on.z * smoothstep(0.45, 1, length(on.xy));
    col += on.z * smoothstep(0.35, 0.05, length(on.xy - float2(-0.35, -0.45))) * float3(0.30, 0.34, 0.40);
    return col * (1 + 0.22 * trail);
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

    int count = 1 + int(8 * amount + 0.5);
    [loop] for (int i = 0; i < count; i++) {
        float r = min(size.x, size.y) * (0.055 + 0.03 * hash(float2(i, 2.3)));
        float3 c = float3(size.x * (i < 5 ? 0.14 + 0.18 * i : 0.23 + 0.18 * (i - 5)), size.y * (0.5 + 0.24 * sin(time * (0.22 + 0.05 * i) + i * 2.1)),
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


// Swell after swell, under a low sun.
float3 waves(float2 mm) {
    float h = mm.y / S, edge = fwidth(mm.y) / S;
    float2 sun = float2(FOCUS.x, S * 0.31), to = (mm + slide(2500) - sun) / S;
    float d = length(to);
    float3 col = lerp(float3(0.030, 0.035, 0.105), float3(0.46, 0.21, 0.25), square(smoothstep(-0.05, 0.46, h)));
    col += float3(0.50, 0.24, 0.12) * exp(-d * 5.5) + float3(0.10, 0.04, 0.06) * exp(-d * 1.8);
    col = lerp(col, float3(1, 0.74, 0.50), smoothstep(0.062, 0.062 - edge * 1.5, d));
    [unroll] for (int i = 0; i < 10; i++) {
        float f = i / 9.0;
        float x = (mm.x + slide(2400 * square(1 - f)).x) / S;
        float k = lerp(8.5, 2.1, sqrt(f)), t = time * lerp(0.10, 0.22, f);
        float swell = sin(x * k + t + i * 2.4) + 0.55 * sin(x * k * 1.73 - t * 0.7 + i * 5.1) + 0.25 * sin(x * k * 3.1 + t * 1.6 + i);
        float y = 0.395 + 0.60 * pow(f, 1.35) + lerp(0.006, 0.040, f) * swell * lerp(0.35, 1.65, amount);
        float under = h - y;
        float3 c = lerp(float3(0.38, 0.19, 0.27), float3(0.075, 0.070, 0.165), smoothstep(0, 0.55, f));
        c = lerp(c, float3(0.014, 0.034, 0.080), smoothstep(0.4, 1, f));
        // Light catches the crest, most of all under the sun.
        float lit = exp(-square((mm.x - sun.x) / (S * lerp(0.16, 0.5, f))));
        c *= lerp(1.5, 0.72, smoothstep(0, 0.05 + 0.10 * f, under));
        c += (0.12 + 0.88 * lit) * exp(-max(under, 0) / (0.004 + 0.012 * f)) * float3(0.55, 0.27, 0.20) * lerp(0.75, 0.28, f);
        col = lerp(col, c, smoothstep(0, edge * 1.6, under));
    }
    return col;
}

float3 nebula(float2 mm) {
    float2 p = (mm + slide(1600)) / S * 1.7 + float2(time * 0.004, 3);
    float2 q = float2(fbm(p + time * 0.006, 3), fbm(p + 5.2 - time * 0.005, 3)) - 0.44;
    float2 r = p * 1.2 + q * 2.1;
    float body = fbm(r, 5), veil = fbm(r * 2.1 + q * 2 + 9, 4);
    float gas = smoothstep(0.17, 0.72, body + 0.35 * (amount - 0.5));
    // Filaments where the veil folds, and lanes of dust in front.
    float thread = pow(1 - abs(veil * 2 - 0.94), 8) * gas;
    float dark = smoothstep(0.46, 0.74, fbm(r * 1.5 - q * 2 + 21, 4));
    float3 tint = lerp(float3(0.07, 0.17, 0.55), float3(0.55, 0.12, 0.46), smoothstep(-0.12, 0.14, q.x));
    tint = lerp(tint, float3(0.04, 0.42, 0.50), smoothstep(-0.02, 0.16, q.y) * 0.85);
    float3 col = float3(0.007, 0.008, 0.026) + gas * (0.25 + 0.75 * gas) * (0.45 + 0.9 * veil) * tint * 0.78;
    col += thread * lerp(float3(0.90, 0.42, 0.40), float3(0.40, 0.75, 0.85), smoothstep(-0.02, 0.14, q.y)) * 0.26;
    // Newborn stars light it from inside.
    float2 heart = (mm + slide(1600) - float2(FOCUS.x, S * 0.38)) / S;
    float core = exp(-dot(heart, heart) * 9) * smoothstep(0.25, 0.8, body * 0.6 + veil * 0.7);
    col += core * lerp(float3(0.90, 0.20, 0.50), float3(1, 0.60, 0.50), core) * 0.85;
    col *= 1 - 0.80 * dark * (1 - 0.6 * core);
    float thin = 1 - 0.65 * gas;
    col += stars(mm + slide(2600), 5, 0.32) * thin * 0.6;
    col += stars(mm + slide(2000) + 57, 12, 0.35) * thin * 0.9;
    col += stars(mm + slide(700) + 191, 34, 0.45) * 1.15;
    return col;
}

// A glade at night, with mist between the trees.
float3 fireflies(float2 mm) {
    float h = mm.y / S;
    float2 moon = (mm + slide(2500) - float2(FOCUS.x, S * 0.36)) / S;
    float light = exp(-dot(moon, moon) * 5);
    float3 mist = lerp(float3(0.021, 0.064, 0.084), float3(0.13, 0.30, 0.27), light);
    float3 col = mist;
    // Shafts of moonlight, slanting down.
    float2 s = turn(moon, 0.42);
    col *= 0.80 + 0.5 * noise(float2(s.x * 11, time * 0.06)) * smoothstep(0.5, -0.1, s.y);
    [unroll] for (int i = 0; i < 5; i++) {
        float f = i / 4.0;
        float2 q = mm + slide(1500 * square(1 - f) + 40);
        float cell = S * lerp(0.075, 0.46, f * f), g = q.x / cell + i * 7.37, id = floor(g);
        float2 r = hash2(float2(id, i * 3.5 + 1));
        float y = q.y / S, floor_y = 0.70 + 0.24 * f + 0.05 * noise(float2(q.x / S * 4 + i * 9, i * 2.7));
        // Trunks lean a little and widen at the root.
        float lean = (r.x - 0.5) * 0.22 * (y - 0.6) + 0.012 * sin(y * 9 + r.y * 30);
        float wide = (0.050 + 0.060 * r.y) * (1 + 1.3 * square(smoothstep(floor_y - 0.20, floor_y + 0.02, y)));
        float bark = i < 2 ? 0 : (noise(float2(q.x / S * lerp(60, 26, f), y * lerp(24, 9, f))) - 0.5) * 0.014;
        float trunk = (wide + bark - abs(frac(g) - 0.32 - 0.36 * r.x - lean)) * cell;
        // Leaves hang in from above, ferns grow from below.
        float hang = lerp(0.20, -0.10, f) + lerp(0.16, 0.26, f) * noise(float2(q.x / S * lerp(6, 2.6, f) + i * 5, 3.3)) - y;
        float leafy = -1e3;
        [branch] if (max(hang, y - floor_y) > -0.10) {
            float2 at = q / S * lerp(34, 17, f) + i * 13 + float2(0.12 * sin(time * 0.35 + i + y * 6), 0);
            float leaves = noise(at) * 0.5 + noise(turn(at, 0.9) * 2.7 + 5) * 0.36 + noise(turn(at, 0.4) * 6.1) * 0.22 - 0.54;
            leafy = max(hang + leaves * 0.20, y - floor_y + leaves * lerp(0.07, 0.11, f)) * S * 0.5;
        }
        float soft = lerp(1.0, 0.45, f);
        float solid = smoothstep(-soft, soft, max(trunk, leafy));
        // The moon is behind, so things are dark, with a faint edge of light on them.
        float3 c = lerp(mist * 0.62, float3(0.004, 0.014, 0.016), pow(f, 0.6));
        float rim = smoothstep(lerp(2.5, 6, f), 0, max(trunk, leafy)) * light;
        c += rim * float3(0.045, 0.10, 0.09) * (1 - 0.5 * f);
        col = lerp(col, c, solid);
        // Mist gathers low between one row and the next.
        float fog = noise(float2(q.x / S * 2.2 + time * 0.02 * (i + 1), y * 5 + i * 4)) * smoothstep(0.35, 0.8, h) * (1 - f);
        col = lerp(col, mist * 1.25 + float3(0.004, 0.012, 0.012), 0.42 * fog);
    }
    [unroll] for (int j = 0; j < 4; j++) {
        float cell = 46 + j * 21;
        float2 g = (mm + slide(900 - 290 * j)) / cell + j * 17.5, id = floor(g), r = hash2(id), r2 = hash2(id + 9.5);
        float there = (id.y + 0.5 - j * 17.5) * cell / S;
        [branch] if (r.x < smoothstep(0.12, 0.65, there) * 0.95 * MUCH) {
            float t = time * (0.16 + 0.12 * r.y);
            float2 at = 0.5 + 0.17 * float2(sin(t * 1.9 + r2.x * 44) + 0.45 * sin(t * 4.3 + r2.y * 9), cos(t * 1.5 + r2.y * 44) + 0.45 * sin(t * 3.7 + r2.x * 9));
            float d = length(frac(g) - at) * cell, size = 0.42 + 0.22 * j;
            float blink = smoothstep(-0.35, 0.75, sin(time * (0.55 + 0.6 * r2.x) + r2.y * 60));
            float halo = exp(-d / (2.1 + 1.15 * j)) * smoothstep(cell * 0.25, 0, d);
            col += blink * (smoothstep(size, size * 0.25, d) * float3(1, 0.95, 0.55) + halo * float3(0.75, 0.66, 0.15) * 0.75);
        }
    }
    return col;
}

// Mountains: sharp where two slopes meet.
float peaks(float x) {
    float sum = 0, amp = 0.55, at = x * 1.9 + 0.8;
    [unroll] for (int i = 0; i < 4; i++) {
        sum += amp * (1 - abs(noise(float2(at, i * 3.5 + 0.5)) * 2 - 1));
        at = at * 2.17 + 3.1;
        amp *= 0.42;
    }
    return sum * sum;
}

float hill_at(float x, float f, int i) {
    return 0.575 + 0.30 * pow(f, 1.2) + lerp(0.018, 0.045, f) * (sin(x * lerp(6, 2.3, f) + i * 2.2) + 0.5 * sin(x * lerp(13, 4.7, f) + i * 4));
}

float3 cabin(float3 col, float2 c, float e) {
    [branch] if (dot(c, c) > 60) return col;
    // Light on the snow and the trees around it, more of it below.
    float2 g = c * float2(1, c.y > 0.6 ? 1.6 : 1);
    col += exp(-dot(g, g) * 0.16) * float3(0.30, 0.15, 0.045) * (0.95 + 0.05 * sin(time * 1.3));
    float3 wood = float3(0.060, 0.036, 0.042), white = float3(0.40, 0.37, 0.52);
    float walls = max(abs(c.x) - 0.95, max(-c.y - 0.2, c.y - 0.62));
    float gable = max(-c.y - 1.05 + abs(c.x) * 0.80, c.y + 0.1);
    col = lerp(col, wood * 1.4, smoothstep(e, -e, max(abs(c.x - 0.55) - 0.12, max(-c.y - 1.25, c.y)))); // chimney
    col = lerp(col, wood, smoothstep(e, -e, min(walls, gable)));
    float slope = -c.y - 1.05 + abs(c.x) * 0.80; // 0 along the roof
    col = lerp(col, white, smoothstep(e, -e, max(abs(slope + 0.02) - 0.13, abs(c.x) - 1.28)));
    float2 w = abs(float2(abs(c.x) - 0.46, c.y - 0.20));
    float pane = smoothstep(e, -e, max(w.x - 0.17, w.y - 0.20)) * (1 - 0.7 * smoothstep(e * 1.5, 0, min(w.x, w.y)));
    pane = max(pane, smoothstep(e, -e, length(c - float2(0, -0.42)) - 0.11));
    return lerp(col, float3(1, 0.70, 0.30), pane);
}

// Dusk over snowy hills, with one window still lit.
float3 snow(float2 mm) {
    float h = mm.y / S, edge = fwidth(mm.y);
    float3 col = lerp(float3(0.045, 0.060, 0.155), float3(0.42, 0.27, 0.36), square(smoothstep(0.0, 0.60, h)));
    col += float3(0.20, 0.10, 0.06) * exp(-square((h - 0.58) / 0.10));
    col += stars(mm + slide(2500), 11, 0.30) * smoothstep(0.32, 0, h) * 0.7;
    // Mountains: light from the left picks out one side of each ridge.
    float x = (mm.x + slide(2000).x) / S;
    float m = peaks(x), top = 0.60 - 0.30 * m, down = h - top;
    // Which way the slope faces, with ridges running down from the top.
    float face = peaks(x + 0.012) - m + (noise(float2(x * 13 + down * 9, down * 8)) + 0.6 * noise(float2(x * 37 - down * 24, down * 21 + 5)) - 0.8) * 0.085;
    float3 rock = lerp(float3(0.135, 0.145, 0.285), float3(0.46, 0.37, 0.49), smoothstep(-0.022, 0.022, face));
    rock = lerp(rock, float3(0.31, 0.24, 0.37), smoothstep(0.02, 0.22, down));
    col = lerp(col, rock, smoothstep(0, edge * 1.5, down * S));
    // The cabin stands on the third hill.
    float2 door = float2(FOCUS.x / S + 0.10, 0);
    door.y = hill_at(door.x, 2 / 3.0, 2) - 0.026;
    [unroll] for (int i = 0; i < 4; i++) {
        float f = i / 3.0;
        float2 q = mm + slide(900 * square(1 - f) + 60);
        float under = q.y - hill_at(q.x / S, f, i) * S, cell = S * lerp(0.016, 0.085, f);
        float3 tree = lerp(float3(0.17, 0.155, 0.275), float3(0.014, 0.022, 0.050), pow(f, 0.6));
        // Trees stand in groups.
        float group = noise(float2(q.x / S * lerp(9, 3.2, f) + i * 7, 2.5));
        float wood = firs(q.x, -under - (group - 0.52) * cell * 4, cell, i * 3 + 1, float2(door.x * S, i < 2 ? 0 : S * 0.15));
        wood = min(wood, -under + 1);
        col = lerp(col, tree, smoothstep(0, edge * 1.5, wood));
        float3 ground = lerp(float3(0.32, 0.27, 0.42), float3(0.085, 0.105, 0.215), pow(f, 0.7));
        ground *= 0.80 + 0.36 * exp(-max(under, 0) / (S * 0.045)) + 0.10 * noise(float2(q.x / S * 5, under / S * 24));
        col = lerp(col, ground, smoothstep(0, edge * 1.5, under));
        if (i == 2) col = cabin(col, (q / S - door) / 0.05, edge / S / 0.05);
    }
    // Flakes, the nearest ones large and out of focus.
    [unroll] for (int j = 0; j < 5; j++) {
        float cell = 8 + j * j * 3.6 + j * 2, fall = 5 + j * 4.5;
        float2 q = mm + slide(1100 >> j) - float2(8 * sin(time * 0.10 + j), time * fall);
        q.x += 0.16 * cell * sin(q.y / cell * 0.9 + j * 2) ;
        float2 g = q / cell + j * 23.5, id = floor(g), r = hash2(id);
        [branch] if (r.x < 0.62 * MUCH) {
            float size = 0.22 + 0.11 * j + (0.10 + 0.06 * j) * r.y, blur = 0.30 + 0.09 * j * j;
            float2 at = 0.28 + 0.44 * hash2(id + 3.5) + 0.08 * sin(time * (0.7 + r.y) + r.x * 50);
            float d = length(frac(g) - at) * cell;
            col += smoothstep(size + blur, max(size - blur, 0), d) * lerp(0.42, 0.30, j / 4.0) * float3(0.86, 0.86, 1);
        }
    }
    return col;
}

// Wax rising and sinking in a lamp.
float3 lava(float2 mm) {
    float2 p = mm + slide(260);
    // Each blob is a soft bump. Where they add up to 1 is the skin, and the mean of where the point is in each, in
    // radii, is the way the skin faces, as on a ball.
    const float steep = 1.7;
    float low = exp(steep * (1 + (p.y - S * 1.05) / (S * 0.07))), high = exp(steep * (1 - (p.y + S * 0.05) / (S * 0.06)));
    float sum = low + high;
    float2 n = float2(0, high - low) * 0.6;
    int count = 8 + int(32 * amount);
    [loop] for (int i = 0; i < count; i++) {
        float2 r = hash2(float2(i, 3.5)), r2 = hash2(float2(i, 8.5));
        float t = time * (0.030 + 0.035 * r.x) + r.y * 6.283;
        float up = abs(frac(t / 6.283) * 2 - 1); // there and back, lingering a little at the ends
        up = lerp(up, up * up * (3 - 2 * up), 0.6);
        float size = S * (0.040 + 0.085 * r2.x * r2.x + 0.015 * r2.y);
        float2 at = float2((frac(i * 0.618 + 0.21) * 1.1 - 0.05) * canvas.x + S * 0.05 * sin(t * 1.7 + r2.x * 9), S * (1.10 - 1.20 * up));
        // Stretched while it moves.
        float2 d = (p - at) / (size * float2(1, 1.24 - 1.1 * square(up - 0.5)));
        float w = exp(steep * (1 - dot(d, d)));
        sum += w;
        n += d * w;
    }
    n /= sum;
    float h = p.y / S, skin = log(sum), edge = fwidth(skin);
    float3 heat = lerp(float3(0.62, 0.07, 0.48), float3(1, 0.33, 0.08), smoothstep(0.05, 0.85, h));
    float3 col = lerp(float3(0.028, 0.010, 0.060), float3(0.135, 0.022, 0.050), smoothstep(0, 1.05, h));
    col += heat * 0.22 * exp(min(skin, 0) * 0.55) * (0.4 + 0.6 * h);
    float z = sqrt(saturate(1 - dot(n, n)));
    // Lit by the bulb below, and glowing where it is thick.
    float3 wax = heat * (0.20 + 0.36 * z + 0.34 * saturate(n.y * 0.8 + 0.35));
    wax += float3(1, 0.50, 0.12) * square(saturate(0.35 + 0.65 * n.y)) * z * 0.30 * smoothstep(0, 1, h);
    wax += pow(saturate(dot(float3(n, z), normalize(float3(-0.40, -0.60, 0.70)))), 24) * float3(1, 0.78, 0.70) * 0.30;
    wax += square(1 - z) * heat * 0.16;
    return lerp(col, wax, smoothstep(-edge, edge, skin));
}

// The sun of 1984, and a grid that comes towards you forever.
float3 sunset(float2 mm) {
    float2 off = (eye.xy - home.xy) * 0.6;
    float horizon = S * 0.585 + off.y, middle = FOCUS.x + off.x, px = fwidth(mm.y);
    float up = (horizon - mm.y) / S, side = (mm.x - middle) / S;
    float3 col;
    [branch] if (up > 0) {
        col = lerp(float3(0.50, 0.07, 0.36), float3(0.105, 0.022, 0.185), smoothstep(0, 0.26, up));
        col = lerp(col, float3(0.016, 0.008, 0.052), smoothstep(0.20, 0.60, up));
        col += stars(mm - off, 8, 0.42) * smoothstep(0.12, 0.45, up);
        float2 to = float2(side, up - 0.185);
        float d = length(to);
        col += float3(0.55, 0.10, 0.30) * exp(-max(d - 0.19, 0) * 8) * 0.55;
        float3 sun = lerp(float3(1, 0.10, 0.46), float3(1, 0.80, 0.28), smoothstep(-0.16, 0.17, to.y));
        // Bands cut out of it, wider towards the bottom.
        float bands = to.y * 34 + time * 0.12, gap = saturate(0.08 - to.y * 4.1) * 0.5;
        float cut = to.y < 0.02 ? smoothstep(-0.5, 0.5, (abs(frac(bands) - 0.5) - gap) / (px / S * 34)) : 1;
        float disc = smoothstep(0.19 + px / S, 0.19 - px / S, d);
        col = lerp(col, sun, disc * cut);
        // Mountains on both sides, lower towards the middle, with a lit edge.
        float x = (mm.x - off.x * 0.7) / S;
        float valley = smoothstep(0.12, 0.55, abs(side));
        float peaks = valley * (0.045 + 0.23 * square(fbm(float2(x * 4.2, 2.5), 4)) * 1.7);
        float under = (peaks - up) * S;
        float3 hill = lerp(float3(0.050, 0.012, 0.100), float3(0.165, 0.028, 0.205), smoothstep(0.06, 0, up));
        col = lerp(col, hill, smoothstep(-px, px, under));
        col += float3(0.20, 0.65, 0.95) * exp(-abs(under) / 0.55) * 0.55 * step(0.004, peaks);
    } else {
        // Where the line of sight meets the ground.
        float t = (S * 0.62 - off.y) / max(-up * S, 0.01), cell = S * lerp(0.17, 0.09, amount);
        float2 g = float2((mm.x - middle) * t + off.x, t * 520 + time * 26) / cell;
        float2 w = float2(t * px * (1 + abs(side / up)), t * t * 520 * px / (S * 0.62)) / cell;
        float2 d = abs(frac(g - 0.5) - 0.5);
        // Lines keep their brightness when they get thinner than a pixel.
        float2 wide = 0.012 + w * 0.75, l = saturate((wide - d) / w + 0.5) * saturate(0.030 / w);
        float2 halo = exp(-d * 13) * saturate(0.2 / w) * 0.22;
        float lines = saturate(max(l.x, l.y) + halo.x + halo.y);
        float far = exp(up * 9);
        col = lerp(float3(0.014, 0.006, 0.045), float3(0.17, 0.020, 0.19), far);
        // The sun on the polished floor.
        col += float3(0.95, 0.20, 0.36) * exp(-square(side / (0.15 - up * 0.35))) * exp(up * 5.5) * 0.42;
        col += lines * lerp(float3(0.10, 0.52, 0.92), float3(1, 0.22, 0.72), smoothstep(-0.30, -0.02, up)) * lerp(0.62, 1, far);
    }
    col += float3(1, 0.35, 0.60) * exp(-abs(up) * 60) * 0.30;
    return col;
}

// Folds of satin.
float folds(float2 p) {
    float t = time * 0.10;
    p += 0.42 * sin(p.yx * 1.35 + float2(t, t * 0.8 + 1.7));
    p += 0.23 * sin(p.yx * 2.60 + float2(-t * 1.1 + 4.1, t * 0.9));
    p += 0.11 * sin(p.yx * 4.90 + float2(t * 1.3, -t + 2.3));
    return sin(p.x * 2.2 + p.y * 1.1) + 0.42 * sin(p.x * 4.7 - p.y * 1.6 + 1.2 + t) + 0.12 * sin(p.x * 11 + p.y * 3 + 2);
}

float3 silk(float2 mm) {
    float2 p = turn((mm + slide(350)) / S * 2.5, -0.42);
    const float e = 0.012;
    float f = folds(p);
    float2 slope = float2(folds(p + float2(e, 0)) - f, folds(p + float2(0, e)) - f) / e;
    float3 n = normalize(float3(-slope * lerp(0.14, 0.46, amount), 1));
    float3 light = normalize(float3(-0.55, -0.45, 0.70)), half_way = normalize(light + float3(0, 0, 1));
    float facing = saturate(dot(n, light)), sheen = saturate(dot(n, half_way));
    float valley = smoothstep(-1.5, 1.2, f);
    float3 col = lerp(float3(0.030, 0.008, 0.055), float3(0.42, 0.055, 0.20), facing * facing) * lerp(0.40, 1.15, valley);
    col += pow(sheen, 9) * float3(0.50, 0.12, 0.22) * 0.55 + pow(sheen, 60) * float3(1, 0.60, 0.55) * 0.30;
    // Light from behind shines through the edges that turn away.
    col += pow(1 - n.z, 3) * float3(0.22, 0.10, 0.50) * 0.9;
    return col;
}

// Blocks.

#define CABIN float2(2, 21)
#define WATER 2.0

// Nearly a sine, and much cheaper. A whole wave from 0 to 1.
float2 wave(float2 at) {
    float2 p = frac(at) * 2 - 1;
    return -4 * p * (1 - abs(p));
}

// Height of the ground in a column, in blocks, where the cabin stands on a flat place.
float ground(float2 c) {
    float2 bend = wave(c * float2(0.0132, 0.0097) + float2(0, 0.159));
    float2 hill = wave(c * float2(0.0167, 0.0215) + bend.yx * float2(0.207, 0.143) + float2(0.095, 0.350));
    float y = 4.2 + dot(hill, 2.6) + clamp((c.y - 44) * 0.24, 0, 5); // and higher ones behind
    float2 d = abs(c - CABIN);
    return floor(lerp(4.5, max(y, 0), smoothstep(5, 11, max(d.x, d.y))));
}

float3 sky(float3 dir) {
    float up = dir.y;
    float west = saturate(dot(normalize(dir.xz), normalize(float2(-0.55, 1))));
    float3 col = lerp(float3(0.48, 0.23, 0.22), float3(0.185, 0.130, 0.275), smoothstep(0, 0.22, up));
    col = lerp(col, float3(0.030, 0.042, 0.120), smoothstep(0.12, 0.60, up));
    return col + float3(0.36, 0.13, 0.02) * pow(west, 8) * exp(-max(up, 0) * 8);
}

// A surface of 16 by 16 pixels, as in the game.
float grain(float2 uv, float3 cell, float far) {
    float2 q = floor(frac(uv) * 16);
    return lerp(hash(q + cell.xz * 16 + cell.y * 5), 0.5, far);
}

float3 blocks(float2 mm) {
    float2 off = (eye.xy - home.xy) * 0.6;
    // Looking slightly down, from a hill.
    float3 from = float3(off.x * 0.012, 12.5 - off.y * 0.008, 0);
    float3 dir = normalize(float3((mm.x - FOCUS.x - off.x) / S * 1.15, (0.44 * S + off.y - mm.y) / S * 1.15, 1));
    float3 col = sky(dir);
    col += stars(mm - off, 13, 0.35) * smoothstep(0.18, 0.5, dir.y);
    // Square clouds, drifting.
    if (dir.y > 0.02) {
        float2 c = dir.xz * (30 / dir.y) + float2(time * 0.35, 0);
        float cloud = step(0.60, noise(floor(c / 7) * 0.45)) * smoothstep(0.02, 0.10, dir.y);
        col = lerp(col, float3(0.46, 0.26, 0.33), cloud * 0.36);
    }

    float2 cell = floor(from.xz), step_to = dir.xz < 0 ? -1 : 1;
    float2 each = 1 / max(abs(dir.xz), 1e-5), next = (dir.xz < 0 ? from.xz - cell : cell + 1 - from.xz) * each;
    float t = 0, hit = -1;
    float3 n = 0;
    int what = 0; // 1 ground, 2 leaves, 3 trunk, 4 wall, 5 roof, 6 water
    float top = 0;
    float2 last = 0;
    const float most = 64; // columns looked at, about
    [loop] for (int i = 0; i < 70 && dot(abs(dir.xz), t) < most; i++) {
        float out_at = min(next.x, next.y);
        float y0 = from.y + dir.y * t, y1 = from.y + dir.y * out_at;
        bool hills = cell.y > 44;
        if (dir.y > 0 && y0 > (hills ? 22.5 : 17.5)) break;
        // One tree in some patches of 7 by 7.
        float2 patch_at = floor(cell / 7), r = hash2(patch_at + 0.5);
        float2 at = patch_at * 7 + 2 + floor(3 * frac(r * 61));
        bool tree = r.x < 0.20 + 0.75 * amount && max(abs(at.x - CABIN.x) - 8, abs(at.y - CABIN.y) - 6) > 0 && at.y > 11;
        // Straight on to the next patch, if there is nothing as high as the ray in this one.
        float2 leave = ((patch_at + max(step_to, 0)) * 7 - from.xz) * step_to * each;
        float gone = min(leave.x, leave.y);
        [branch] if (!tree && !hills && min(y0, from.y + dir.y * gone) > 11) {
            last = leave.x < leave.y ? float2(1, 0) : float2(0, 1);
            cell = lerp(floor(from.xz + dir.xz * gone), patch_at * 7 + (step_to > 0 ? 7 : -1), last);
            next = (step_to > 0 ? cell + 1 - from.xz : from.xz - cell) * each;
            t = gone;
            continue;
        }
        float3 side = float3(-step_to.x * last.x, 0, -step_to.y * last.y);
        top = 0;
        [branch] if (hills || min(y0, y1) < 10) top = ground(cell); // it is never higher there
        float2 d = abs(cell - CABIN);
        bool home_here = d.x < 4 && d.y < 3;
        float high = home_here ? 8 : top;
        // The column itself: its side where the ray comes in, or its top.
        if (y0 < high) { hit = t; n = side; what = home_here && y0 > 4 ? 4 : 1; break; }
        if (y1 < high && !home_here) { hit = (high - from.y) / dir.y; n = float3(0, 1, 0); what = 1; break; }
        // A roof in steps, one block out on every side.
        if (d.x < 5 && d.y < 4) {
            float r = 8 + 3 - d.y;
            if (y0 >= r - 1 && y0 < r) { hit = t; n = side; what = 5; break; }
            if (y0 >= r && y1 < r) { hit = (r - from.y) / dir.y; n = float3(0, 1, 0); what = 5; break; }
            if (home_here && y1 < r) { hit = t; n = side; what = y0 < 8 ? 4 : 5; break; }
        }
        float2 a = abs(cell - at);
        [branch] if (tree && max(a.x, a.y) < 3) {
            float foot = ground(at);
            if (foot > WATER) {
                float trunk = foot + 3 + floor(r.y * 3), ring = max(a.x, a.y);
                float hi = trunk + (ring > 1 ? 1 : ring + a.x + a.y > 1.5 ? 2 : 3), lo = trunk - 1;
                bool corner = a.x + a.y > 3.5;
                if (!corner) {
                    if (y0 >= lo && y0 < hi) { hit = t; n = side; what = 2; break; }
                    if (y0 >= hi && y1 < hi) { hit = (hi - from.y) / dir.y; n = float3(0, 1, 0); what = 2; break; }
                    if (y0 < lo && y1 >= lo) { hit = (lo - from.y) / dir.y; n = float3(0, -1, 0); what = 2; break; }
                }
                if (ring < 0.5 && y0 < lo) { hit = t; n = side; what = 3; break; }
            }
        }
        if (y1 < WATER) { hit = (WATER - 0.15 - from.y) / dir.y; n = float3(0, 1, 0); what = 6; break; }
        t = out_at;
        last = next.x < next.y ? float2(1, 0) : float2(0, 1);
        cell += step_to * last;
        next += each * last;
    }
    float3 haze = sky(normalize(float3(dir.x, 0.015, dir.z)));
    float3 back = col;
    // The sea goes on to the horizon, with the last light on it.
    if (dir.y < 0) {
        float away = (WATER - 0.15 - from.y) / dir.y, calm = 1 / (1 + away * 0.03);
        float2 ripple = floor((from.xz + dir.xz * away) * 4) / 4;
        float swell = (noise(ripple * 0.9 + time * 0.35) - 0.5) * calm;
        back = sky(normalize(float3(dir.x + swell * 0.12, -dir.y * 0.55 + swell * 0.10, dir.z))) * (0.60 + 0.5 * swell) + float3(0.01, 0.03, 0.05);
        back = lerp(back, haze, 0.85 * (1 - exp(-square(away / 260))));
    }
    if (hit < 0 || what == 6) return back;

    float3 p = from + dir * hit;
    float2 uv = n.y != 0 ? p.xz : n.x != 0 ? float2(p.z, -p.y) : float2(p.x, -p.y);
    float3 at = float3(cell.x, floor(p.y - n.y * 0.5), cell.y);
    float far = smoothstep(22, 60, hit), g = grain(uv, at, far);
    float down = top - p.y, tint = hash(cell + 0.5);
    float3 c;
    float glow = 0;
    if (what == 1) {
        float3 grass = lerp(float3(0.16, 0.25, 0.085), float3(0.24, 0.33, 0.11), g) * (0.85 + 0.3 * tint);
        float3 dirt = lerp(float3(0.17, 0.105, 0.065), float3(0.27, 0.18, 0.115), g), stone = lerp(0.17, 0.28, g) * float3(1, 1, 1.08);
        if (top <= WATER) c = lerp(float3(0.42, 0.36, 0.23), float3(0.52, 0.45, 0.30), g);
        else if (n.y > 0) c = grass;
        else c = down < 0.18 + 0.13 * (hash(float2(floor(uv.x * 16), at.y)) > 0.5) ? grass : down < 3 ? dirt : stone;
        if (top > 13) c = n.y > 0 || down < 0.3 ? lerp(0.62, 0.75, g) : stone;
    } else if (what == 2) {
        c = lerp(float3(0.050, 0.105, 0.040), float3(0.15, 0.235, 0.075), g * g) * (0.8 + 0.4 * tint);
    } else if (what == 3) {
        c = lerp(float3(0.12, 0.080, 0.045), float3(0.22, 0.15, 0.085), grain(uv * float2(1, 0.25), at, far));
    } else if (what == 4) {
        // Planks between logs, with windows, and vines that have taken over part of it.
        float2 d = cell - CABIN;
        bool corner = abs(d.x) == 3 && abs(d.y) == 2;
        float plank = step(0.12, frac(p.y * 4)) * 0.25 + 0.75;
        c = corner ? lerp(float3(0.11, 0.072, 0.040), float3(0.19, 0.13, 0.075), g) : lerp(float3(0.30, 0.205, 0.115), float3(0.40, 0.28, 0.16), g) * plank;
        bool window = at.y > 4.5 && at.y < 6.5 && (n.z != 0 ? abs(d.x) == 2 : abs(d.y) == 0);
        bool door = at.y < 5.5 && n.z != 0 && d.x == 0;
        if (window) {
            float2 f = abs(frac(uv) - 0.5);
            bool frame = max(f.x, f.y) > 0.43 || min(f.x, f.y) < 0.05;
            glow = frame ? 0 : 0.95 + 0.05 * sin(time * 2.3);
        } else if (door) c = lerp(float3(0.16, 0.10, 0.05), float3(0.22, 0.14, 0.07), g);
        else if (hash(float2(uv.x * 1 + 40, at.y * 0.06)) > 0.0 && hash(floor(uv * float2(8, 4)) + 3) < saturate(0.62 - (8 - p.y) * 0.14 + 0.3 * (tint - 0.5)))
            c = lerp(float3(0.07, 0.14, 0.045), float3(0.15, 0.25, 0.08), g);
    } else if (what == 5) {
        c = lerp(float3(0.115, 0.060, 0.045), float3(0.19, 0.105, 0.075), g);
        // Moss, creeping up from the eaves.
        if (noise(floor(uv * 8) * 0.35 + cell.y * 3.1) * 0.7 + 0.3 * hash(floor(uv * 8) + cell) < 0.60 - 0.07 * (p.y - 7))
            c = lerp(float3(0.065, 0.125, 0.045), float3(0.13, 0.215, 0.075), g);
    }
    // The low sun from the left, behind; the sky from above.
    float lit = n.y > 0 ? 0.50 : n.x < 0 ? 1.0 : n.z < 0 ? 0.20 : n.y < 0 ? 0.08 : 0.16;
    c *= lit * float3(1.5, 0.92, 0.62) + float3(0.30, 0.36, 0.58);
    // The cabin's windows light what is near them.
    float3 lamp = float3(CABIN.x + 0.5, 5.5, CABIN.y - 3.5) - p;
    c += c * float3(4.2, 2.1, 0.7) * saturate(0.55 + dot(n, normalize(lamp))) / (1 + dot(lamp, lamp) * 0.22);
    c = lerp(c, float3(1, 0.66, 0.24), glow);
    c = lerp(c, haze, 1 - exp(-square(hit / 48)));
    return lerp(c, back, smoothstep(most * 0.62, most - 3, dot(abs(dir.xz), hit))); // as far as is looked
}

// The three colours asked for, instead of the effect's own: dark to bright, by how bright it would have been.
float3 toned(float3 c) {
    float t = pow(saturate(dot(saturate(c), float3(0.36, 0.48, 0.16))), 0.7) * 2;
    return lerp(lerp(tones[0].rgb, tones[1].rgb, saturate(t)), tones[2].rgb, saturate(t - 1));
}

float4 ps_effect(V v) : SV_Target {
    float3 col = EFFECT(place.xy + through_glass(v.uv) * place.zw);
    [branch] if (tones[0].w > 0) col = toned(col);
    float4 c = looked(col);
    // Dither, so dark gradients don't band.
    float2 r = hash2(v.pos.xy + 0.5);
    c.rgb += (r.x + r.y - 1) / 255;
    return c;
}
