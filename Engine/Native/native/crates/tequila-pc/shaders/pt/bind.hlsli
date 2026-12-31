// How the passes that read the title's own views get at them. VIPT (noasden,
// GPL-3.0) runs these on the root signatures of the title's passes; here they
// have one of their own, so that no pipeline of the title changes: the words
// the title's pass holds in its lists for the entries a pass asks for
// ("pt.rs", each pass's "takes") come as root constants, in that order.
#define BOUND "RootFlags(CBV_SRV_UAV_HEAP_DIRECTLY_INDEXED), RootConstants(num32BitConstants=24,b0), " \
    "UAV(u247,space=1), SRV(t253,space=1), " \
    "StaticSampler(s2,filter=FILTER_MIN_MAG_MIP_LINEAR,addressU=TEXTURE_ADDRESS_CLAMP,addressV=TEXTURE_ADDRESS_CLAMP,addressW=TEXTURE_ADDRESS_CLAMP)"
cbuffer Words : register(b0) { uint4 words[6]; };
RWByteAddressBuffer world : register(u247, space1);
ByteAddressBuffer shifts : register(t253, space1);
SamplerState linearClamp : register(s2);

uint wordOf(uint k) { return words[k >> 2][k & 3u]; }
uint slotOf(uint k) { return min(wordOf(k) & 0xfffffffu, 999999u); }
// A view of bytes and where in it they start: bit 31 says that they lie in the
// heap-wide one, else the view at that slot, moved by what "shifts" has for it.
uint2 bufferOf(uint k)
{
    uint v = wordOf(k);
    if (v >> 31u) return uint2(606783u, v << 4u);
    uint slot = slotOf(k);
    return uint2(slot, shifts.Load(slot << 2u));
}
struct Bytes
{
    uint2 at;
    uint Load(uint o) { ByteAddressBuffer b = ResourceDescriptorHeap[at.x]; return b.Load(at.y + o); }
    uint2 Load2(uint o) { ByteAddressBuffer b = ResourceDescriptorHeap[at.x]; return b.Load2(at.y + o); }
    uint3 Load3(uint o) { ByteAddressBuffer b = ResourceDescriptorHeap[at.x]; return b.Load3(at.y + o); }
    uint4 Load4(uint o) { ByteAddressBuffer b = ResourceDescriptorHeap[at.x]; return b.Load4(at.y + o); }
    uint4 row(uint i) { return Load4(i << 4u); } // of constants
};
Bytes bytesOf(uint k) { Bytes b; b.at = bufferOf(k); return b; }
#define PICTURE(T, name, k) T name = ResourceDescriptorHeap[slotOf(k)]
