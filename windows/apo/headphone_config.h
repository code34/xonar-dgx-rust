#pragma once
#include "dgx_apo_ffi.h"
#include <type_traits>
static_assert(sizeof(DgxHeadphoneBand)==16 && std::is_standard_layout_v<DgxHeadphoneBand>);
enum class HeadphoneSetup { unchanged, enabled, invalid };
inline HeadphoneSetup setup_headphone(DgxContext* ctx, uint32_t word) noexcept {
    const uint32_t id=word&255u, amount=(word>>8)&255u;
    if ((word>>16)!=0 || id>1 || amount>100) return HeadphoneSetup::invalid;
    if (id==0 || amount==0) return HeadphoneSetup::unchanged;
    // Gentle subset inspired by the public Cloud Alpha wired AutoEq curve.
    // The correction is a model starting point, not ear-specific measurement.
    constexpr DgxHeadphoneBand alpha[]{
        {0,733.f,4.5f,.92f}, {0,4324.f,4.f,2.87f},
        {0,6110.f,-3.f,3.21f}, {2,10000.f,-3.f,.70f}
    };
    return dgx_apo_prepare_headphone_eq_v1(ctx,alpha,4,alpha,4,amount)==0
        ? HeadphoneSetup::enabled : HeadphoneSetup::invalid;
}
