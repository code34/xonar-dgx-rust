// Tests the exact Windows configuration helper with the real Rust DSP.
// No driver installation, COM, registry or playback.
#include "room_config.h"
#include <algorithm>
#include <array>
#include <cmath>
#include <cstdio>
#include <cstring>

#define VERIFY(x) do { if (!(x)) { std::fprintf(stderr, "Failed: %s (%d)\n", #x, __LINE__); return 1; } } while (0)

int main() {
    constexpr unsigned frames = 2048;
    const float flat[10]{};
    std::array<uint8_t,65536> profile{};
    for (unsigned k=0;k<16;++k) {
        const double tap = k/2%2 == k%2 ? 0.5 : 0.16;
        std::memcpy(&profile[k*4096 + (k%3)*8], &tap, sizeof tap);
    }
    uint64_t settings = 0;
    for (unsigned i=0;i<10;++i) settings |= uint64_t{12} << (5*i);
    std::array<float,frames*2> src{}, quiet{};
    src[0] = 0.25f;
    std::array<decltype(src),4> rendered{};
    decltype(src) noRoom{};
    for (uint32_t choice : {0u,1u,2u,3u}) {
        auto* ctx = dgx_apo_create(48000, 2, 3, frames, profile.data(), profile.size(), flat, 0.0f);
        VERIFY(ctx);
        VERIFY(setup_room(ctx, 4) == RoomSetup::invalid);
        VERIFY(setup_room(ctx, choice) == (choice == 0 ? RoomSetup::unchanged : RoomSetup::enabled));
        VERIFY(dgx_apo_enable_live(ctx, settings) == 0);
        VERIFY(dgx_apo_process(ctx, src.data(), rendered[choice].data(), frames) >= 0);
        if (choice == 0) noRoom=rendered[0];
        else VERIFY(noRoom == rendered[choice]);
        VERIFY(dgx_apo_update_scene(ctx, uint64_t{3} << 58) == 0);
        VERIFY(dgx_apo_process(ctx, quiet.data(), rendered[choice].data(), frames) >= 0);
        VERIFY(dgx_apo_scene_settled(ctx) == (uint64_t{3} << 58));
        VERIFY(dgx_apo_reset(ctx) == 0);
        VERIFY(dgx_apo_process(ctx, src.data(), rendered[choice].data(), frames) >= 0);
        VERIFY(dgx_apo_update_live(ctx, settings | (uint64_t{1} << 55)) == 0);
        decltype(src) out{}, flatWave{};
        flatWave.fill(0.026f);
        VERIFY(dgx_apo_process(ctx, flatWave.data(), out.data(), frames) >= 0);
        VERIFY(std::equal(out.begin()+1200, out.end(), flatWave.begin()+1200));
        dgx_apo_destroy(ctx);
    }
    VERIFY(rendered[0] != rendered[1] && rendered[1] != rendered[2] && rendered[0] != rendered[3]);
    for (const auto& y : rendered) for (float v : y) VERIFY(std::isfinite(v) && std::abs(v) <= 1.0f);
    std::puts("Room preference -> native C++ helper -> Rust DSP (4 choices, dry bypass): OK");
}
