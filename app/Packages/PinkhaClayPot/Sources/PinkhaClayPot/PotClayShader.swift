/// The clay itself, computed on the GPU: colour, relief and roughness of every
/// point of the pot. It reads the point's place in space and not its texture
/// coordinate, so the grain keeps its size everywhere and shows no seam.
///
/// Kept as source: a compiled Metal library would need a bundle, which the
/// logo script does not have.
enum PotClayShader {
    static let source = #"""
    #include <metal_stdlib>
    using namespace metal;

    constant float kUnderside = 0, kFoot = 1, kBody = 2, kLip = 3, kInside = 4;

    struct Ring { float radius, height, openness, zone; };
    struct Settings { uint width, height, ringCount; float length; };

    // MARK: Noise

    static float hash(int3 p) {
        uint3 q = uint3(p) * uint3(1597334673u, 3812015801u, 2798796415u);
        uint n = (q.x ^ q.y ^ q.z) * 1597334673u;
        n = (n ^ (n >> 15)) * 2246822519u;
        return float(n ^ (n >> 13)) * (1.0 / 4294967295.0);
    }

    static float noise(float3 p) {
        int3 i = int3(floor(p));
        float3 f = fract(p);
        f = f * f * f * (f * (f * 6 - 15) + 10);
        float4 near = float4(hash(i), hash(i + int3(1,0,0)), hash(i + int3(0,1,0)), hash(i + int3(1,1,0)));
        float4 far = float4(hash(i + int3(0,0,1)), hash(i + int3(1,0,1)), hash(i + int3(0,1,1)), hash(i + int3(1,1,1)));
        float4 z = mix(near, far, f.z);
        float2 y = mix(z.xz, z.yw, f.x);
        return mix(y.x, y.y, f.y) * 2 - 1;
    }

    static float clouds(float3 p, int octaves) {
        float sum = 0, size = 0.5;
        for (int i = 0; i < octaves; i++) {
            sum += size * noise(p);
            p = p * 2.03 + 17.17;
            size *= 0.5;
        }
        return sum;
    }

    // Distance to the nearest of a few scattered grains, in grain radii.
    // `pick` tells the grains apart.
    static float grains(float3 p, float share, thread float &pick) {
        int3 cell = int3(floor(p));
        float nearest = 9;
        pick = 0;
        for (int x = -1; x <= 1; x++) for (int y = -1; y <= 1; y++) for (int z = -1; z <= 1; z++) {
            int3 c = cell + int3(x, y, z);
            if (hash(c + 71) > share) continue;
            float3 centre = float3(c) + 0.2 + 0.6 * float3(hash(c), hash(c + 311), hash(c + 733));
            float radius = 0.16 + 0.26 * hash(c + 199);
            float d = length(p - centre) / radius;
            if (d < nearest) { nearest = d; pick = hash(c + 977); }
        }
        return nearest;
    }

    // MARK: Shape

    struct Spot { float3 place; float openness, zone, progress; };

    static Spot spot(float progress, float turn, constant Ring *rings, constant Settings &s) {
        float at = clamp(progress, 0.0, 1.0) * float(s.ringCount - 1);
        uint low = min(uint(at), s.ringCount - 2);
        float t = at - float(low);
        Ring a = rings[low], b = rings[low + 1];
        float angle = turn * 2 * M_PI_F;
        float radius = mix(a.radius, b.radius, t);
        Spot r;
        r.place = float3(radius * cos(angle), mix(a.height, b.height, t), radius * sin(angle));
        r.openness = mix(a.openness, b.openness, t);
        // The change of zone is a line drawn by hand, not a machined one.
        r.zone = t < 0.5 ? a.zone : b.zone;
        r.progress = progress;
        return r;
    }

    // The leaf pressed under the foot while the clay was soft: 1 inside it,
    // with a raised rib and veins.
    static float leaf(float2 p) {
        float c = cos(0.6), sn = sin(0.6);
        p = float2(c * p.x - sn * p.y, sn * p.x + c * p.y);
        p.y += 0.02;
        p *= 0.74;
        float along = clamp((p.y + 0.2) / 0.4, 0.0, 1.0);
        float width = 0.165 * pow(sin(M_PI_F * pow(along, 0.8)), 0.85);
        float blade = smoothstep(0.0, 0.012, width - abs(p.x)) * step(abs(p.y), 0.2);
        float rib = 1 - smoothstep(0.003, 0.009, abs(p.x));
        float slant = p.y - abs(p.x) * 0.9;
        float veins = 1 - smoothstep(0.003, 0.009, abs(fract(slant / 0.058) - 0.5) * 0.058);
        veins *= smoothstep(0.0, 0.03, width - abs(p.x));
        float stem = (1 - smoothstep(0.005, 0.012, abs(p.x + 0.02 * sin((p.y + 0.2) * 14))))
            * step(-0.275, p.y) * step(p.y, -0.18);
        return max(blade * (1 - 0.75 * max(rib, veins)), stem);
    }

    // Height of the clay above the smooth pot, in belly radii.
    static float relief(Spot s) {
        float3 p = s.place;
        // Smoothed by a wet finger, the lip has less tooth than the belly.
        float tooth = s.zone == kLip ? 0.40 : 0.85;
        if (s.zone == kFoot || s.zone == kUnderside) tooth = 1.35;

        float h = 0.00062 * tooth * noise(p * 118);
        h += 0.00042 * tooth * noise(p * 262);
        // The wheel drags the grit around: scratches run along the turn.
        float around = atan2(p.z, p.x);
        float3 drag = float3(cos(around) * 5, sin(around) * 5, 0) + float3(0, 0, s.progress * 520);
        h += 0.00055 * tooth * noise(drag);
        h += 0.0016 * clouds(p * 5.5, 3);

        float pick;
        float pit = grains(p * 21, 0.10, pick);
        h -= 0.0035 * (1 - smoothstep(0.35, 1.0, pit)) * step(0.45, pick);
        float grit = grains(p * 34 + 9, 0.12, pick);
        h += 0.0016 * (1 - smoothstep(0.2, 1.1, grit));

        if (s.zone == kUnderside) h -= 0.011 * leaf(p.xz);
        return h;
    }

    static float3 linear(float3 c) {
        return select(pow((c + 0.055) / 1.055, 2.4), c / 12.92, c <= 0.04045);
    }

    static float3 encoded(float3 c) {
        c = saturate(c);
        return select(1.055 * pow(c, 1 / 2.4) - 0.055, c * 12.92, c <= 0.0031308);
    }

    static float3 colour(Spot s, float h) {
        float3 p = s.place;
        float3 clay = linear(float3(0.755, 0.430, 0.250));
        float3 ember = linear(float3(0.625, 0.290, 0.150));
        float3 sand = linear(float3(0.835, 0.560, 0.345));
        float3 slip = linear(float3(0.800, 0.670, 0.520));

        // The flame did not lick every side alike.
        float flame = clouds(p * 1.35 + 3.1, 4);
        float3 c = mix(clay, ember, smoothstep(-0.02, 0.50, flame + 0.22 * -p.y) * 0.75);
        c = mix(c, sand, smoothstep(0.05, 0.55, clouds(p * 1.8 - 7.7, 4) + 0.12 * p.y) * 0.55);
        c *= 1 + 0.10 * clouds(p * 14, 3);

        if (s.zone == kLip) c = mix(c, sand, 0.22);

        // Under the foot the slip was wiped off: raw, paler clay.
        float bare = 1 - smoothstep(-0.722, -0.706, p.y + 0.010 * clouds(p * 7, 3));
        if (s.zone == kInside || s.zone == kLip) bare = 0;
        if (s.zone == kUnderside) bare = 1;
        c = mix(c, slip * (1 + 0.12 * clouds(p * 6, 3)), bare);

        // Smoke went in through the mouth: the inside is nearly black.
        if (s.zone == kInside) {
            float3 smoke = linear(float3(0.600, 0.420, 0.265));
            float reach = smoothstep(0.80, 0.68, p.y + 0.03 * clouds(p * 5, 3));
            c = mix(c, smoke * (1 + 0.5 * clouds(p * 9, 3)), reach);
        }

        // Grain: sand everywhere, then a few grains of iron and of quartz.
        c *= 1 + 0.24 * noise(p * 105) + 0.17 * noise(p * 230);
        float pick;
        float iron = grains(p * 30 + 4, 0.42, pick);
        c = mix(c, c * 0.34, (1 - smoothstep(0.35, 0.85, iron)) * step(pick, 0.6) * 0.75);
        float quartz = grains(p * 46 + 40, 0.22, pick);
        c = mix(c, sand * 1.25, (1 - smoothstep(0.30, 0.80, quartz)) * step(pick, 0.5)
                * (s.zone == kInside ? 0.10 : 0.55));

        // Darker where the relief is hollow, as dust and shade stay there.
        c *= 1 + clamp(h * 60, -0.35, 0.16);
        if (s.zone == kUnderside) c *= 1 - 0.42 * leaf(p.xz);

        float shade = s.zone == kInside ? s.openness : mix(0.55, 1.0, s.openness);
        return c * shade;
    }

    // MARK: Baking

    kernel void bake(constant Ring *rings [[buffer(0)]],
                     constant Settings &s [[buffer(1)]],
                     device uchar4 *colours [[buffer(2)]],
                     device uchar4 *normals [[buffer(3)]],
                     device uchar *roughness [[buffer(4)]],
                     device uchar *openness [[buffer(5)]],
                     device uchar *burnish [[buffer(6)]],
                     uint2 at [[thread_position_in_grid]]) {
        float turn = (float(at.x) + 0.5) / float(s.width);
        float progress = (float(at.y) + 0.5) / float(s.height);
        uint index = at.y * s.width + at.x;

        Spot here = spot(progress, turn, rings, s);
        float h = relief(here);

        float radius = max(length(here.place.xz), 0.004);
        float step = 0.0016;
        Spot beside = spot(progress, turn + step / (2 * M_PI_F * radius), rings, s);
        Spot beyond = spot(progress + step / s.length, turn, rings, s);
        beside.zone = here.zone;
        beyond.zone = here.zone;
        float3 normal = normalize(float3((h - relief(beside)) / step, (h - relief(beyond)) / step, 1));

        float rough = here.zone == kLip ? 0.30 : 0.42;
        if (here.zone == kInside) rough = 0.62;
        if (here.zone == kFoot || here.zone == kUnderside) rough = 0.86;
        rough += 0.10 * clouds(here.place * 3.3, 3) + 0.10 * noise(here.place * 118);

        // Rubbed with a pebble before the firing: the belly a little, the lip more.
        float rubbed = 0;
        if (here.zone == kLip) rubbed = 0.75;
        if (here.zone == kBody) rubbed = mix(0.40, 0.62, smoothstep(-0.70, 0.55, here.place.y));
        rubbed *= 0.88 + 0.35 * clouds(here.place * 3.9 + 5, 3);

        burnish[index] = uchar(saturate(rubbed) * 255 + 0.5);
        colours[index] = uchar4(uchar3(encoded(colour(here, h)) * 255 + 0.5), 255);
        normals[index] = uchar4(uchar3(saturate(normal * 0.5 + 0.5) * 255 + 0.5), 255);
        roughness[index] = uchar(saturate(rough) * 255 + 0.5);
        openness[index] = uchar(saturate(here.openness) * 255 + 0.5);
    }
    """#
}
