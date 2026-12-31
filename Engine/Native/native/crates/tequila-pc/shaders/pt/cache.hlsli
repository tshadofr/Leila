// The light cache: how much light falls on the surfaces of the world, kept in
// cells of space that grow with their distance from the camera, by the way they
// face. A path that lands on a known cell ends there with all the light of the
// place, however often it bounced before. Each frame some of the cells in use
// get new light ("cells"): the sun, lamps, and what one ray around finds, which
// ends on a cell itself. The idea of NVIDIA's SHaRC; the code is our own.
#define CELL_M 0.125      // the smallest, up to CELL_NEAR metres away
#define CELL_NEAR 10.0
#define CELL_SURE 3.0    // from so many turns of light on a cell is believed
#define CELL_OLD 7.0    // and no more than so many are remembered
#define NO_CELL 0xffffffffu
float cellSize(float away, out uint level)
{
    level = uint(clamp(ceil(log2(max(away, 1e-3) / CELL_NEAR)), 0.0, 15.0));
    return CELL_M * float(1u << level);
}
// One of 54: the axis it is nearest to, and whether it leans to the others.
// Walls and floors are never on the edge of two.
uint facing(float3 n)
{
    float3 a = abs(n);
    uint axis = a.x > a.y && a.x > a.z ? 0u : a.y > a.z ? 1u : 2u;
    float3 m = axis == 0u ? n.xyz : axis == 1u ? n.yzx : n.zxy;
    uint u = m.y > 0.4 ? 2u : m.y < -0.4 ? 0u : 1u, v = m.z > 0.4 ? 2u : m.z < -0.4 ? 0u : 1u;
    return (axis * 2u + (m.x < 0.0 ? 1u : 0u)) * 9u + u * 3u + v;
}
// The key of a cell and the first of the eight places it can be at.
uint2 cellKey(float3 p, float3 n, float size, uint level)
{
    int3 c = int3(floor((p + n * (0.13 * size)) / size));
    uint side = level | facing(n) << 4;
    uint h = hash32(uint(c.x) ^ hash32(uint(c.y) ^ hash32(uint(c.z) ^ hash32(side + 0x51ed270bu))));
    uint check = hash32(h ^ (uint(c.x) * 0x9e3779b1u + uint(c.y) * 0x85ebca77u + uint(c.z) * 0xc2b2ae3du + side)) | 1u;
    return uint2(check, h & (CELLS - 8u));
}
uint cellFind(uint2 key)
{
    uint4 a = world.Load4(OFF_KEY + key.y * 4u), b = world.Load4(OFF_KEY + key.y * 4u + 16u);
    bool4 c = a == key.x, d = b == key.x;
    if (any(c)) return key.y + (c.x ? 0u : c.y ? 1u : c.z ? 2u : 3u);
    return any(d) ? key.y + (d.x ? 4u : d.y ? 5u : d.z ? 6u : 7u) : NO_CELL;
}
// The cell of a place (absolute). "make": a new one if there is none, in the
// place of one that nothing asked for lately if there is no room.
uint cellAt(float3 p, float3 n, float size, uint level, bool make)
{
    uint2 key = cellKey(p, n, size, level);
    uint check = key.x, first = key.y, i;
    uint keys[8];
    uint4 a = world.Load4(OFF_KEY + first * 4u), b = world.Load4(OFF_KEY + first * 4u + 16u);
    keys[0] = a.x; keys[1] = a.y; keys[2] = a.z; keys[3] = a.w; keys[4] = b.x; keys[5] = b.y; keys[6] = b.z; keys[7] = b.w;
    [unroll] for (i = 0; i < 8u; i++) if (keys[i] == check) return first + i;
    if (!make) return NO_CELL;
    a = world.Load4(OFF_ASKED + first * 4u); b = world.Load4(OFF_ASKED + first * 4u + 16u);
    uint asked[8];
    asked[0] = a.x; asked[1] = a.y; asked[2] = a.z; asked[3] = a.w; asked[4] = b.x; asked[5] = b.y; asked[6] = b.z; asked[7] = b.w;
    uint best = 8u, age = 8u;
    [unroll] for (i = 0; i < 8u; i++)
    {
        uint its = keys[i] == 0u ? 0xffffffffu : gTick - asked[i];
        if (its > age) { age = its; best = i; }
    }
    if (best == 8u) return NO_CELL;
    uint was = keys[best], old;
    best += first;
    world.InterlockedCompareExchange(OFF_KEY + best * 4u, was, check, old);
    if (old == check) return best;
    if (old != was) return NO_CELL;
    // The cells grow and shrink as the camera goes: the one that was there until now
    // says how much light there is, and new rays soon count for more than it does.
    // Else each step left dark squares on the walls.
    uint4 lit = 0u, lit1 = 0u;
    uint from = cellFind(cellKey(p, n, size * 2.0, level + 1u));
    if (from == NO_CELL && level > 0u) from = cellFind(cellKey(p, n, size * 0.5, level - 1u));
    if (from != NO_CELL)
    {
        lit = world.Load4(OFF_LIT + from * 32u); lit1 = world.Load4(OFF_LIT + from * 32u + 16u);
        if (f16tof32(lit.w) >= CELL_SURE) lit.w = (lit.w & 0xffff0000u) | f32tof16(CELL_SURE); else { lit = 0u; lit1 = 0u; }
    }
    world.Store4(OFF_LIT + best * 32u, lit);
    world.Store4(OFF_LIT + best * 32u + 16u, lit1);
    return best;
}
// 32 bytes each: the light that comes there straight from the sun and lamps, for
// how many turns it counts (half) and when it last had one (16 bits); the light
// that comes from all else, and how both go lately (2 halves).
struct Lit { bool known; float3 all, rest; }; // "rest": what of it has bounced
Lit cellLight(uint cell)
{
    Lit l;
    uint4 v = cell == NO_CELL ? 0u : world.Load4(OFF_LIT + cell * 32u);
    l.known = f16tof32(v.w) >= CELL_SURE;
    l.rest = l.known ? asfloat(world.Load3(OFF_LIT + cell * 32u + 16u)) : 0.0;
    l.all = l.known ? asfloat(v.xyz) + l.rest : 0.0;
    if (!all(isfinite(l.all))) l.known = false;
    return l;
}
// All the light that comes to a place (from the camera) but straight from the sun and
// lamps, as the title has it from its last frame: 9 numbers of spherical harmonics a colour
// for each probe of its nested grids. 0a5d4f9047b3dce4 writes them; a53a7977fe762268 reads
// them this way and takes the same light at the end of its own rays. False: nothing known.
float3 probeLight(ByteAddressBuffer b, uint at, float3 n)
{
    uint4 v[4] = { b.Load4(at), b.Load4(at + 16u), b.Load4(at + 32u), uint4(b.Load2(at + 48u), 0u, 0u) };
    float4 r[7];
    [unroll] for (uint i = 0u; i < 7u; i++)
    {
        uint2 w = i & 1u ? v[i >> 1].zw : v[i >> 1].xy;
        r[i] = float4(f16tof32(w.x), f16tof32(w.x >> 16), f16tof32(w.y), f16tof32(w.y >> 16));
    }
    return max(0.886227 * r[0].rgb
             + 1.023328 * (n.x * float3(r[0].w, r[1].w, r[2].w) + n.y * r[1].rgb + n.z * r[2].rgb)
             + 0.858085 * (n.x * n.z * r[3].rgb + n.y * n.z * r[4].rgb + n.x * n.y * r[5].rgb)
             + 0.429043 * (n.x * n.x - n.y * n.y) * float3(r[3].w, r[4].w, r[5].w)
             + (0.743125 * n.z * n.z - 0.247708) * r[6].rgb, 0.0);
}
bool stored(float3 p, float3 n, out float3 light)
{
    light = 0.0;
    uint4 v = world.Load4(OFF_STORED), w = world.Load4(OFF_STORED + 16u);
    if (gTick - world.Load(OFF_STORED + 32u) > 1u || any(uint4(v.x, v.z, w.x, w.z) == 606782u)) return false;
    ByteAddressBuffer own = ResourceDescriptorHeap[v.x], lit = ResourceDescriptorHeap[v.z];
    Texture2D<float4> depths = ResourceDescriptorHeap[w.z];
    uint2 grid = own.Load2(v.y + 1420u);
    uint levels = min(own.Load(v.y + 1840u), 5u);
    float2 texel = asfloat(own.Load2(v.y + 1748u));
    if (any(grid == 0u) || any(grid > 256u)) return false;
    float3 n3 = float3(grid.xx, grid.y);
    [loop] for (uint c = 0u; c < levels; c++)
    {
        // The last frame's grids, as the list is the last frame's: 1668 and 1508. This frame's stand at 1588 and 1428.
        float4 to = asfloat(own.Load4(v.y + 1668u + c * 16u)), middle = asfloat(own.Load4(v.y + 1508u + c * 16u));
        float3 scale = float3(asfloat(own.Load(v.y + 1600u + c * 16u)).xx, to.w);
        float half_ = asfloat(own.Load(v.y + 1440u + c * 16u));
        // From half a cell in front of the surface: the probes behind it are in the dark.
        float3 q = p + n * (half_ / n3.x), at = q * scale + to.xyz;
        if (!all(abs(at) < 1.0)) continue;
        at = clamp(n3 * (at * 0.5 + 0.5) - 0.5, 0.0, n3 - 1.0);
        float3 low = min(floor(at), max(n3 - 2.0, 0.0)), part = at - low, sum = 0.0;
        float all_ = 0.0, most = 3.4641 * half_ / n3.x;
        [loop] for (uint i = 0u; i < 8u; i++)
        {
            float3 up = float3(i & 1u, (i >> 1) & 1u, i >> 2), share = lerp(1.0 - part, part, up);
            float worth = share.x * share.y * share.z;
            if (!(worth > 1e-4)) continue;
            uint3 g = min(uint3(low + up), uint3(grid.xx, grid.y) - 1u);
            uint place = g.z + grid.y * (g.y + grid.x * (g.x + grid.x * c)), probe;
            if (w.y == 0xffffffffu) { Buffer<float4> list = ResourceDescriptorHeap[w.x]; probe = asuint(list[place].x); }
            else { ByteAddressBuffer list = ResourceDescriptorHeap[w.x]; probe = list.Load(w.y + place * 4u); }
            if (probe & 0x20000000u) continue; // (none: all ones)
            float3 way = float3(half_, half_, middle.w) * ((float3(g) + 0.5) / n3 * 2.0 - 1.0) + middle.xyz - q;
            float far = max(length(way), 1e-6);
            way /= far;
            float faces = dot(way, n);
            if (faces <= 0.0) continue;
            // How far it sees this way: a square of 8 x 8 on an octahedron, areas kept.
            float2 a = abs(way.xy);
            float r = sqrt(saturate(1.0 - abs(way.z))), f = 0.63661977 * atan(min(a.x, a.y) / max(max(a.x, a.y), 1e-20));
            if (a.x < a.y) f = 1.0 - f;
            float2 o = float2(r - r * f, r * f);
            if (way.z > 0.0) o = 1.0 - o.yx; // ("way" goes to the probe: it looks back along it)
            o *= float2(way.x > 0.0 ? -1.0 : 1.0, way.y > 0.0 ? -1.0 : 1.0);
            probe &= 131071u;
            float4 d = min(abs(depths.GatherRed(wrapLinear, (float2((uint2(probe & 127u, probe >> 7) * 10u) | 1u) + 4.0 + 4.0 * o) * texel)), most);
            float4 clear_ = step(far, d);
            float2 b = frac(4.0 * o + 3.5);
            float sees = lerp(lerp(clear_.w, clear_.z, b.x), lerp(clear_.x, clear_.y, b.x), b.y) * faces;
            if (sees < 0.2) sees *= 25.0 * sees * sees;
            worth *= sees;
            if (!(worth > 0.0)) continue;
            sum += worth * probeLight(lit, v.w + probe * 56u, n);
            all_ += worth;
        }
        if (all_ < 1e-3) continue;
        light = sum / all_ * asfloat(w.w);
        return all(isfinite(light));
    }
    return false;
}
// The light on a place (from the camera) as the cache has it. The first to ask
// in a frame leaves the place behind, for the light the cell gets next.
Lit lightOn(float3 p, float3 n, float size, uint level)
{
    float3 at = p + gCam.position, t, k;
    uint own = cellAt(at, n, size, level, true);
    if (own != NO_CELL && world.Load(OFF_ASKED + own * 4u) != gTick)
    {
        uint old;
        world.InterlockedMax(OFF_ASKED + own * 4u, gTick, old);
        if (old != gTick) world.Store4(OFF_PLACE + own * 16u, uint4(asuint(at), packNormal(n)));
    }
    // One of the cells around, by how near they are: no edge of a cell shows.
    frame(n, t, k);
    float2 u = float2(rnd(), rnd()) - 0.5;
    Lit l = cellLight(cellAt(at + (t * u.x + k * u.y) * size, n, size, level, false));
    if (!l.known) l = cellLight(own);
    return l;
}
