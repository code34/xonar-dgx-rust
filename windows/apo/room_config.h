#pragma once
#include "dgx_apo_ffi.h"

enum class RoomSetup { unchanged, enabled, invalid };

inline RoomSetup setup_room(DgxContext* ctx, uint32_t choice) noexcept {
    if (choice == 0) return RoomSetup::unchanged;
    if (choice > 2) return RoomSetup::invalid;
    return dgx_apo_prepare_directional_room_v1(ctx, static_cast<float>(choice)) == 0
        ? RoomSetup::enabled : RoomSetup::invalid;
}
