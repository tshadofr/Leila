// What lies on top of each surface of the picture: varnish, water, or the fibres of velvet (src/render/raw.rs, `matter`). Ray Reconstruction is told of
// it (guides.hlsl), for the rays mirror from that layer, and not from what is under it.
//
// The numbers are those of the engine's own CS_GenerateMaterialMasks (f0c91b4d2578f5bf), whose choice of a layer by chance is made for good here: the
// one it takes more often than not. (That the denoiser should be told of the varnish: Water by Champagne, b7b313b8, GPL-3.0-or-later.)
//
//   dxc -T cs_6_0 -E main -Fo raw_matter.dxil raw_matter.hlsl
cbuffer Set : register(b0) {
    uint2 extent;
};
Texture2D<float4> colour_in : register(t0);
Texture2D<float4> wet_in : register(t1);
Texture2D<float4> facing_in : register(t2);
Texture2D<float4> specular_in : register(t3);
Texture2D<float4> open_in : register(t4);
Texture2D<float4> extra_in : register(t5);
ByteAddressBuffer scales : register(t6);
/// x: how the layer faces (24 bits), how rough it is (8). y: how much of it there is (8 bits), what it is (guides.hlsl, `LAYER_*`), velvet's colour (16).
/// Nought: nothing lies on it.
RWTexture2D<uint2> layer_out : register(u0);

#define LAYER_COAT 0x100u
#define LAYER_WET 0x200u
#define LAYER_VELVET 0x400u
#define LAYER_BRIGHT 0x800u

float3 oct24(float3 rgb) {
    uint3 b = uint3(round(255.0 * rgb));
    float2 e = 0.000488400517 * float2(b.x | (b.y & 15u) << 8, b.y >> 4 | b.z << 4) - 1.0;
    float3 n = float3(e, 1.0 - abs(e.x) - abs(e.y));
    float t = saturate(-n.z);
    n.xy += float2(n.x >= 0.0 ? -t : t, n.y >= 0.0 ? -t : t);
    return normalize(n);
}
uint pack24(float3 n) {
    n /= abs(n.x) + abs(n.y) + abs(n.z);
    float t = saturate(-n.z);
    float2 e = n.xy + float2(n.x >= 0.0 ? t : -t, n.y >= 0.0 ? t : -t);
    uint2 q = uint2(round(saturate(e * 0.5 + 0.5) * 4095.0));
    return q.x | q.y << 12;
}
// A direction told beside the surface's own.
float3 beside(float3 n, float2 g) {
    float s = n.z >= 0.0 ? 1.0 : -1.0, inv = 1.0 / (s + n.z);
    float b1x = s * n.x * n.x * inv - 1.0, b2x = inv * n.y * n.x, b2y = inv * n.y * n.y - s;
    float2 uv = g * 2.0 - 1.0;
    float x = (uv.x + uv.y) * 0.5, y = (uv.x - uv.y) * 0.5;
    float3 t = normalize(float3(x, y, 1.0 - abs(x) - abs(y)));
    return float3(b1x * t.x + b2x * t.y + t.z * n.x, t.x * s * b2x + b2y * t.y + t.z * n.y, t.z * n.z + t.x * s * n.x + t.y * n.y);
}
float3 linear555(uint v) {
    float3 c = float3(v & 31u, (v >> 5) & 31u, (v >> 10) & 31u) / 31.0;
    return float3(c.r > 0.04045 ? pow((c.r + 0.055) / 1.055, 2.4) : c.r / 12.92,
                  c.g > 0.04045 ? pow((c.g + 0.055) / 1.055, 2.4) : c.g / 12.92,
                  c.b > 0.04045 ? pow((c.b + 0.055) / 1.055, 2.4) : c.b / 12.92);
}

[numthreads(8, 8, 1)]
void main(uint3 id : SV_DispatchThreadID) {
    uint2 at = id.xy;
    if (any(at >= extent)) return;
    layer_out[at] = 0u;
    float4 facing = facing_in[at];
    if (!any(facing.yzw)) return;
    float4 colour = colour_in[at], specular = specular_in[at], extra = extra_in[at];
    uint kind = uint(255.0 * colour.w + 0.5) & 31u;
    // shortcut: eyes (21, 22) are told as they were; their wet film is laid by constants that are not read here.
    if (kind == 21u || kind == 22u) return;
    float open = 1.0 - open_in[at].y, base = 1.0 - facing.x;
    float3 n = oct24(facing.yzw);

    float threshold = f16tof32(scales.Load(504u) >> 16);
    float4 film = wet_in[at];
    float wet = saturate((1.0 - film.w - threshold) / (0.503921568 - threshold));
    if (!(wet > 0.0)) wet = 0.0; // (and where it is no number)

    bool coated = kind == 1u || (kind >= 13u && kind <= 17u);
    float coat = 0.0, coat_rough = 1.0;
    bool bright = false;
    if (kind == 15u || kind == 16u) {
        uint both = uint(255.0 * specular.w + 0.5);
        coat = float(both & 15u) / 15.0;
        coat_rough = float(both >> 4) / 15.0;
        bright = (kind == 15u ? uint(255.0 * extra.y + 0.5) : uint(1.99218738 * extra.y + 0.00392156886)) != 0u;
    } else if (coated) {
        uint high = uint(1.99218738 * specular.w + 0.00392156886);
        coat = saturate(2.00787401 * (specular.w - 0.501960814 * float(high)));
        coat_rough = kind == 1u ? extra.x : (kind == 14u ? extra.w : extra.y);
        bright = high != 0u;
    }
    coat *= open;
    if (coated) base = lerp(base, max(base, coat_rough), coat);

    float3 velvet = 0.0;
    float fuzz = base;
    if (kind == 7u) { velvet = extra.xyz; fuzz = extra.w; }
    else if (kind == 18u || kind == 19u) {
        velvet = linear555((uint(255.0 * extra.w + 0.5) << 8) + uint(255.0 * extra.z + 0.5));
        fuzz = kind == 19u ? specular.y : asfloat(scales.Load(316u));
    }
    else if (kind == 20u) velvet = sqrt(colour.xyz) * extra.w;
    velvet = saturate(velvet * (open * (1.0 - wet)));

    uint what = 0u;
    float much = 0.0, rough = base;
    if (coat > 0.0) {
        what = LAYER_COAT | (bright ? LAYER_BRIGHT : 0u);
        much = coat;
        if (2.0 * coat >= 0.5) {
            rough = coat_rough;
            n = kind == 1u ? oct24(extra.yzw) : (kind == 14u ? n : beside(n, extra.zw));
        }
    } else if (any(velvet > 0.0)) {
        what = LAYER_VELVET;
        much = open;
        rough = fuzz;
    }
    // Water lies on top of all that.
    if (5.0 * wet >= 0.5 && any(film.xyz)) {
        what |= LAYER_WET;
        n = oct24(film.xyz);
        rough = kind == 6u ? 1.0 - 0.4 * wet : base * (1.0 - wet * wet);
    }
    if (what == 0u || !all(isfinite(n)) || !isfinite(rough)) return;
    uint3 tint = uint3(round(velvet * float3(31.0, 63.0, 31.0)));
    layer_out[at] = uint2(pack24(n) | uint(round(saturate(rough) * 255.0)) << 24,
                          uint(round(saturate(much) * 255.0)) | what | (tint.r | tint.g << 5 | tint.b << 11) << 16);
}
