// The same fade for the width of the lobe and the share of the traced light.
static const float PAINT_END = 0.48;
float PaintWeight(float rough) { return 1.0 - smoothstep(0.36, PAINT_END, rough); }

// raw_energy keeps a half distance in bits 0..15, the original roughness byte in 16..23,
// and this bit for paint. Zero means that the engine supplied all the light.
static const uint PAINT_BIT = 1u << 24;

// How wide a mirror spreads: smooth ones less than their roughness says. (`mirrorSpread` of VIPT 0.3.4 by noasden, GPL-3.0, at 0.8 of its sharpest: polished, no looking glass; guides.hlsl
// tells Ray Reconstruction the same.)
float Spread(float rough) {
    return rough * rough * lerp(1.0, lerp(rough, 1.0, smoothstep(0.12, 0.3, rough)), 0.8);
}

float TracedRoughness(float rough, bool paint) {
    return paint ? lerp(rough, min(rough, 0.12), PaintWeight(rough)) : rough;
}

float SourceRoughness(uint choice) { return float((choice >> 16) & 255u) / 255.0; }
float TracedWeight(uint choice) {
    return (choice & PAINT_BIT) != 0u ? PaintWeight(SourceRoughness(choice)) : 1.0;
}

float ChosenDistance(float stock, uint choice) {
    if (choice == 0u) return stock;
    float ours = f16tof32(choice & 65535u);
    float weight = TracedWeight(choice);
    return weight == 1.0 || !(stock > 0.0) ? ours : lerp(stock, ours, weight);
}
