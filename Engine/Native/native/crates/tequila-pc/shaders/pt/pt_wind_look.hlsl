// What the program that bends the trees finds in the views it was given: the curve of the wind (its t9) through its own sampler and texel by texel, and
// the record that takes the wind away, looked up as it does. Only while somebody wants it (src/render/pt/atwork.rs).
#define ROOT "RootFlags(CBV_SRV_UAV_HEAP_DIRECTLY_INDEXED), RootConstants(num32BitConstants=2, b0)," \
    "DescriptorTable(SRV(t0, flags=DESCRIPTORS_VOLATILE | DATA_VOLATILE))," \
    "DescriptorTable(SRV(t252, space=1, flags=DESCRIPTORS_VOLATILE | DATA_VOLATILE))," \
    "DescriptorTable(Sampler(s0, flags=DESCRIPTORS_VOLATILE)), UAV(u0)"

cbuffer Call : register(b0) { uint put_at; uint table_at; }
Texture1D<float4> curve : register(t0);
ByteAddressBuffer tables : register(t252, space1);
SamplerState sampler_of_it : register(s0);
RWByteAddressBuffer found : register(u0);

// As that program has it: a view's number and where its bytes begin.
uint2 Raw(uint word) {
    bool part = (int)word < 0;
    return uint2(min(part ? 606783u : (word & 268435455u), 999999u), part ? (word << 4) : ((word >> 26) & 12u));
}

[RootSignature(ROOT)]
[numthreads(1, 1, 1)]
void main() {
    uint width, levels, bytes;
    curve.GetDimensions(0, width, levels);
    uint2 words = tables.Load2(table_at);
    found.Store4(put_at, uint4(width, levels, words));
    uint2 rule = Raw(words.y), branches = Raw(words.x);
    ByteAddressBuffer rule_bytes = ResourceDescriptorHeap[rule.x];
    ByteAddressBuffer branch_bytes = ResourceDescriptorHeap[branches.x];
    for (uint i = 0; i < 3; ++i) found.Store4(put_at + 16 + 16 * i, rule_bytes.Load4(rule.y + 16 * i));
    branch_bytes.GetDimensions(bytes);
    found.Store4(put_at + 64, uint4(bytes, branch_bytes.Load3(branches.y)));
    for (uint s = 0; s < 32; ++s) found.Store2(put_at + 128 + 8 * s, asuint(curve.SampleLevel(sampler_of_it, (s + 0.5) / 32.0, 0).xy));
    for (uint t = 0; t < 64; ++t) found.Store2(put_at + 384 + 8 * t, asuint(curve.Load(int2(t * max(width, 1u) / 64, 0)).xy));
}
