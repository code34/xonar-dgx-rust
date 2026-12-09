// Test the exact setup helper used at APO lock, against the real Rust DSP.
// No driver, registry, COM registration or sound device needed.
#include "headphone_config.h"
#include <algorithm>
#include <array>
#include <cmath>
#include <cstdio>

#define VERIFY(x) do { if (!(x)) { std::fprintf(stderr, "Failed: %s (%d)\n", #x, __LINE__); return 1; } } while (0)

int main() {
    constexpr unsigned frames = 4096;
    const float flat[10]{};
    auto* ctx = dgx_apo_create(48000, 2, 3, frames, nullptr, 0, flat, 0.0f);
    VERIFY(ctx);
    uint64_t settings = 0;
    for (unsigned i = 0; i < 10; ++i) settings |= uint64_t{12} << (5*i);
    VERIFY(dgx_apo_enable_live(ctx, settings) == 0);

    std::array<float, frames*2> src{}, out{}, dry{}, full{};
    for (unsigned i = 0; i < frames; ++i) {
        const float tone = static_cast<float>(0.07 * std::sin(i * (6.283185307179586 * 250.0 / 48000.0)));
        src[2*i] = tone;
        src[2*i+1] = -tone*0.5f;
    }
    const auto energy = [](const auto& data, unsigned ear) {
        double sum = 0;
        const auto frameCount = data.size() / 2;
        for (auto i = frameCount / 2; i < frameCount; ++i) {
            const double x = data[2*i+ear];
            sum += x*x;
        }
        return sum;
    };
    VERIFY(setup_headphone(ctx, 0) == HeadphoneSetup::unchanged);
    VERIFY(dgx_apo_process(ctx, src.data(), dry.data(), frames) >= 0);
    VERIFY(src == dry);
    VERIFY(setup_headphone(ctx, 1u | (100u << 8)) == HeadphoneSetup::enabled);
    VERIFY(setup_headphone(ctx, 1u | (101u << 8)) == HeadphoneSetup::invalid);
    VERIFY(dgx_apo_process(ctx, src.data(), full.data(), frames) >= 0);
    const double ratio = energy(full,0)/energy(full,1);
    VERIFY(std::abs(ratio-4.0) < 1e-5);
    VERIFY(std::abs(10.0*std::log10(energy(full,0)/energy(dry,0))) > 0.1);
    VERIFY(setup_headphone(ctx, 1u | (50u << 8)) == HeadphoneSetup::enabled);
    VERIFY(dgx_apo_process(ctx, src.data(), out.data(), frames) >= 0);
    VERIFY(std::abs(10.0*std::log10(energy(out,0)/energy(full,0))) > 0.1);
    VERIFY(dgx_apo_update_live(ctx, settings | (uint64_t{1} << 55)) == 0);
    VERIFY(dgx_apo_process(ctx, src.data(), out.data(), frames) >= 0);
    VERIFY(std::equal(out.begin()+frames, out.end(), src.begin()+frames));
    dgx_apo_destroy(ctx);
    std::puts("Headphone configuration -> native C++ helper -> Rust DSP: OK");
}
