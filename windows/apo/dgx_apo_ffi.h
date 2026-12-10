#pragma once
#include <stddef.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

typedef struct DgxContext DgxContext;
// Preparation/destruction are non-real-time. A live context has one owner.
DgxContext* dgx_apo_create(uint32_t rate, uint32_t channels, uint32_t mask,
    uint32_t max_frames, const uint8_t* profile, size_t profile_len,
    const float* ten_eq_gains, float headroom_db);
// Input/output buffers must be distinct and valid for frames * channels.
int32_t dgx_apo_process(DgxContext* context, const float* input, float* output,
    uint32_t frames);
int32_t dgx_apo_reset(DgxContext* context);
// Non-real-time configuration and telemetry; exclusive context ownership.
int32_t dgx_apo_set_makeup_gain(DgxContext* context, float db);
int32_t dgx_apo_prepare_profile(DgxContext* context, uint32_t index, const uint8_t* profile, size_t profile_len);
int32_t dgx_apo_prepare_alternate(DgxContext* context, const uint8_t* profile, size_t profile_len);
typedef struct DgxHeadphoneBand {
    uint32_t kind;
    float hz, gain_db, q;
} DgxHeadphoneBand;
int32_t dgx_apo_prepare_headphone_eq_v1(DgxContext* context,
    const DgxHeadphoneBand* left, uint32_t left_count,
    const DgxHeadphoneBand* right, uint32_t right_count, uint32_t strength);
int32_t dgx_apo_set_headphone_strength_v1(DgxContext* context, uint32_t amount);
int32_t dgx_apo_prepare_directional_room_v1(DgxContext* context, float gain);
int32_t dgx_apo_set_room_character_v1(DgxContext* context, uint32_t legacy);
int32_t dgx_apo_set_room_depth_v1(DgxContext* context, uint32_t choice);
uint32_t dgx_apo_casque_settled_v1(const DgxContext* context);
int32_t dgx_apo_set_expansion_policy_v1(DgxContext* context, uint32_t legacy);
int32_t dgx_apo_enable_live(DgxContext* context, uint64_t packed);
int32_t dgx_apo_update_live(DgxContext* context, uint64_t packed);
// Audio owner only, after a successful non-empty block. UINT64_MAX if not settled.
uint64_t dgx_apo_live_settled(const DgxContext* context);
int32_t dgx_apo_update_scene(DgxContext* context, uint64_t word);
uint64_t dgx_apo_scene_settled(const DgxContext* context);
void dgx_apo_set_scene_metering(DgxContext* context, uint32_t enabled);
uint32_t dgx_apo_scene_peaks(const DgxContext* context, float* eight_peaks);
void dgx_apo_quality_metrics(const DgxContext* context, float* three_metrics);
uint32_t dgx_apo_limited_frames(const DgxContext* context);
void dgx_apo_destroy(DgxContext* context);

#ifdef __cplusplus
}
#endif
