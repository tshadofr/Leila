// Max Ray Tracing (Beer RR) without path tracing: where water or glass is in front, Ray Reconstruction is told of the water or the pane in the place of
// what lies behind it, for the light our programs put there is what their own rays met (src/render/raw_layers.hlsl, src/render/rr_paths.rs).
// From VCRR by sh4rron (commits 2f48d16 and ab7cb00, GPL-3.0-or-later), which names larp-more-better v0.8 (`rrraw/guides/water.rs`, `glass.rs`) as its
// source; that calm water has a roughness of nought is from Tequila's `rr/water.rs`, after VODKA (GPL-3.0-or-later).
//
//   dxc -T cs_6_0 -E main -Fo surface_guides.dxil surface_guides.hlsl
//
// `oct24` and `EnvBRDFApprox2` are those of guides.hlsl.
cbuffer Constants : register(b0) {
    uint2 size;
    // 1: the water is there; 2: the glass.
    uint sources;
    uint unused;
    float3 right;
    float scale_x;
    float3 up;
    float scale_y;
    float3 back;
    float unused_too;
};
Texture2D<float> depth_in : register(t0);
// The engine's mask of what is seen through.
Texture2D<float> through_in : register(t1);
Texture2D<float4> water_in : register(t2);
Texture2D<float> water_depth_in : register(t3);
Texture2D<float2> water_hit : register(t4);
Texture2D<uint> water_owner : register(t5);
// The way the pane faces (24 bits), how rough it is (5 bits), and its depth.
Texture2D<uint2> pane_in : register(t6);
Texture2D<float2> pane_hit : register(t7);
Texture2D<uint> pane_owner : register(t8);
RWTexture2D<float4> specular_out : register(u0);
RWTexture2D<float4> normals_out : register(u1);
RWTexture2D<float> hit_out : register(u2);
// For mirror_motion.hlsl, as its water and its glass: all ones is water; else red says what is seen through.
RWTexture2D<unorm float4> front_out : register(u3);

#define finite(x) ((asuint(x) & 0x7f800000u) != 0x7f800000u)

float3 oct24(uint p) {
    float2 e = float2((float)(p & 0xfff), (float)((p >> 12) & 0xfff)) / 2047.5 - 1.0;
    float3 n = float3(e, 1.0 - abs(e.x) - abs(e.y));
    float t = saturate(-n.z);
    n.x -= n.x >= 0.0 ? t : -t;
    n.y -= n.y >= 0.0 ? t : -t;
    return normalize(n);
}

float3 EnvBRDFApprox2(float3 SpecularColor, float alpha, float NoV) {
    NoV = saturate(abs(NoV));
    float4 X;
    X.x = 1.f;
    X.y = NoV;
    X.z = NoV * NoV;
    X.w = NoV * X.z;
    float4 Y;
    Y.x = 1.f;
    Y.y = alpha;
    Y.z = alpha * alpha;
    Y.w = alpha * Y.z;
    float2x2 M1 = float2x2(0.99044f, -1.28514f, 1.29678f, -0.755907f);
    float3x3 M2 = float3x3(1.f, 2.92338f, 59.4188f, 20.3225f, -27.0302f, 222.592f, 121.563f, 626.13f, 316.627f);
    float2x2 M3 = float2x2(0.0365463f, 3.32707f, 9.0632f, -9.04756f);
    float3x3 M4 = float3x3(1.f, 3.59685f, -1.36772f, 9.04401f, -16.3174f, 9.22949f, 5.56589f, 19.7886f, -20.2123f);
    float bias = dot(mul(M1, X.xy), Y.xy) * rcp(dot(mul(M2, X.xyw), Y.xyw));
    float scale = dot(mul(M3, X.xy), Y.xy) * rcp(dot(mul(M4, X.xzw), Y.xyw));
    bias *= saturate(SpecularColor.g * 50);
    return mad(SpecularColor, max(0, scale), max(0, bias));
}

bool is_water(uint2 p) {
    float d = water_depth_in[p];
    return d > 0.0 && d <= 1.0 && any(water_in[p] > 0.0);
}

bool is_pane(uint2 pane) {
    float d = asfloat(pane.y);
    return (pane.x & 0xffffffu) != 0u && d > 0.0 && d <= 1.0;
}

// How far the light went that is mirrored here: the pixel's own ray, or the nearest one of the same surface. Below nought is the sky; nought: no ray.
float far(bool pane, float3 n, uint2 p) {
    static const int2 around[25] = {
        int2(0, 0),
        int2(-1, 0), int2(1, 0), int2(0, -1), int2(0, 1),
        int2(-1, -1), int2(1, -1), int2(-1, 1), int2(1, 1),
        int2(-2, 0), int2(2, 0), int2(0, -2), int2(0, 2),
        int2(-2, -1), int2(-2, 1), int2(2, -1), int2(2, 1),
        int2(-1, -2), int2(1, -2), int2(-1, 2), int2(1, 2),
        int2(-2, -2), int2(2, -2), int2(-2, 2), int2(2, 2)
    };
    uint2 grid;
    if (pane) pane_hit.GetDimensions(grid.x, grid.y);
    else water_hit.GetDimensions(grid.x, grid.y);
    if (any(grid == 0u)) return 0.0;
    int2 center = int2(min(p * grid / size, grid - 1u));
    int2 stride = int2((size + grid - 1u) / grid);
    [loop] for (uint i = 0u; i < 25u; ++i) {
        int2 tap = center + around[i];
        int2 at = int2(p) + around[i] * stride;
        if (any(tap < 0) || any(tap >= int2(grid)) || any(at < 0) || any(at >= int2(size))) continue;
        uint word = pane ? pane_owner[tap] : water_owner[tap];
        // (Bit 29: no ray of this frame, but light from around.)
        if (word == 0xffffffffu || (pane ? (word & 0xa0000000u) != 0x80000000u : (word & 0x20000000u) != 0u)) continue;
        float d = pane ? pane_hit[tap].x : water_hit[tap].x;
        if (!finite(d) || d == 0.0) continue;
        if (i != 0u) {
            if (pane) {
                uint2 other = pane_in[at];
                if (!is_pane(other) || dot(n, oct24(other.x & 0xffffffu)) <= 0.95) continue;
            } else if (!is_water(at)) {
                continue;
            }
        }
        return d < 0.0 ? 65504.0 : min(d, 65504.0);
    }
    return 0.0;
}

[numthreads(8, 8, 1)]
void main(uint3 id : SV_DispatchThreadID) {
    uint2 p = id.xy;
    if (any(p >= size)) return;
    // The larger depth is the nearer.
    float nearest = depth_in[p];
    float3 n = 0.0;
    float rough = 0.0, head_on = 0.0;
    float4 front = float4(saturate(through_in[p]), 0.0, 0.0, 0.0);
    bool pane = false;
    if ((sources & 1u) != 0u && is_water(p) && water_depth_in[p] >= nearest * 0.999) {
        uint4 s = (uint4)round(saturate(water_in[p]) * 255.0);
        n = oct24(s.x | (s.y << 8) | (s.z << 16));
        rough = (float)(s.w & 63u) / 63.0;
        head_on = 0.02;
        nearest = water_depth_in[p];
        front = 1.0;
    }
    if ((sources & 2u) != 0u) {
        uint2 word = pane_in[p];
        if (is_pane(word) && asfloat(word.y) >= nearest * 0.999) {
            n = oct24(word.x & 0xffffffu);
            rough = (float)((word.x >> 24) & 31u) / 31.0;
            head_on = 0.04;
            front = float4(1.0, 0.0, 0.0, 0.0);
            pane = true;
        }
    }
    front_out[p] = front;
    if (head_on == 0.0) return;
    float2 ndc = (float2(p) + 0.5) / float2(size) * float2(2.0, -2.0) + float2(-1.0, 1.0);
    float3 ray = normalize(ndc.x / scale_x * right + ndc.y / scale_y * up - back);
    specular_out[p] = float4(EnvBRDFApprox2(head_on.xxx, rough * rough, saturate(dot(n, -ray))), 1.0);
    normals_out[p] = float4(n, rough);
    hit_out[p] = far(pane, n, p);
}
