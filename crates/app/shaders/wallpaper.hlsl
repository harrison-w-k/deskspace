cbuffer Frame : register(b0) {
    float4 crop;    // part of the picture this monitor shows: x, y, w, h in 0..1
    float4 place;   // this monitor in the room, in mm from the top left of all monitors: x, y, w, h
    float2 canvas;  // all monitors together, in mm
    float time;     // seconds
    float pad;
    float2 used;    // part of a decoded texture that holds picture (decoders pad it)
    uint full_range;
    uint bt601;
    float3 eye;     // the viewer, in mm from the top left of all monitors; z towards them
    uint has_depth;
    float3 home;    // the viewer when nothing is followed
    float amount;   // how much there is of an effect, 0..1, 0.5 being as designed
    float4 slack;   // xy: spare picture on each side, 0..1 of it; zw: the middle of the primary monitor, in mm
    float4 glass[3]; // from a point of this monitor to the point of the flat wall seen through it
    float4 look[3]; // this monitor's red, green and blue, from the picture's and 1
    float4 tones[3]; // an effect's own dark, middle and bright colour, if w is 1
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
