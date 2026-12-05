#pragma once

#include <ntddk.h>
#include <portcls.h>

#ifdef __cplusplus
extern "C" {
#endif

#define DGX_DMA_ENGINE_STEREO       0
#define DGX_DMA_ENGINE_MULTICHANNEL 1
#define DGX_DMA_PLAN_VALID          (1ULL << 63)

typedef struct _DGX_WAVE_RT_DMA_BUFFER {
    PMDL Mdl;
    PHYSICAL_ADDRESS PhysicalAddress;
    ULONG BufferBytes;
    ULONG PeriodBytes;
    ULONG BufferCountDwordsMinusOne;
    ULONG PeriodCountDwordsMinusOne;
    ULONG OffsetFromFirstPage;
    MEMORY_CACHING_TYPE CacheType;
} DGX_WAVE_RT_DMA_BUFFER, *PDGX_WAVE_RT_DMA_BUFFER;

/*
 * Allocate physically contiguous, nonpaged pages below 4 GiB. The CMI8788
 * exposes one 32-bit base address per DMA engine and cannot consume an SG list.
 * These routines are PASSIVE_LEVEL only.
 */
NTSTATUS DgxAllocateContiguousDmaBuffer(
    PPORTWAVERTSTREAM PortStream,
    UCHAR Engine,
    ULONG RequestedBytes,
    ULONG PeriodBytes,
    PDGX_WAVE_RT_DMA_BUFFER Buffer
);

VOID DgxFreeContiguousDmaBuffer(
    PPORTWAVERTSTREAM PortStream,
    PDGX_WAVE_RT_DMA_BUFFER Buffer
);

/* Rust no_std validation and register-count planner. */
ULONGLONG dgx_oxygen_dma_plan(
    UCHAR Engine,
    ULONGLONG DmaAddress,
    ULONG BufferBytes,
    ULONG PeriodBytes
);

#ifdef __cplusplus
}
#endif
