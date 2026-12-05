#include "oxygen_dma_buffer.h"

NTSTATUS DgxAllocateContiguousDmaBuffer(
    PPORTWAVERTSTREAM PortStream,
    UCHAR Engine,
    ULONG RequestedBytes,
    ULONG PeriodBytes,
    PDGX_WAVE_RT_DMA_BUFFER Buffer
)
{
    PAGED_CODE();

    if (PortStream == nullptr || Buffer == nullptr ||
        RequestedBytes == 0 || PeriodBytes == 0) {
        return STATUS_INVALID_PARAMETER;
    }

    RtlZeroMemory(Buffer, sizeof(*Buffer));

    PHYSICAL_ADDRESS lowAddress = {};
    PHYSICAL_ADDRESS highAddress = {};
    highAddress.QuadPart = 0xFFFFFFFFULL;

    PMDL mdl = PortStream->AllocateContiguousPagesForMdl(
        lowAddress,
        highAddress,
        static_cast<SIZE_T>(RequestedBytes));
    if (mdl == nullptr) {
        return STATUS_INSUFFICIENT_RESOURCES;
    }

    const ULONG pageCount = PortStream->GetPhysicalPagesCount(mdl);
    if (pageCount == 0) {
        PortStream->FreePagesFromMdl(mdl);
        return STATUS_DEVICE_CONFIGURATION_ERROR;
    }

    const ULONGLONG allocatedBytes =
        static_cast<ULONGLONG>(pageCount) * PAGE_SIZE;
    const PHYSICAL_ADDRESS physicalBase =
        PortStream->GetPhysicalPageAddress(mdl, 0);

    if (physicalBase.QuadPart < 0 ||
        physicalBase.HighPart != 0 ||
        allocatedBytes == 0 ||
        allocatedBytes > MAXULONG ||
        static_cast<ULONGLONG>(physicalBase.QuadPart) >
            static_cast<ULONGLONG>(MAXULONG) - (allocatedBytes - 1)) {
        PortStream->FreePagesFromMdl(mdl);
        return STATUS_DEVICE_CONFIGURATION_ERROR;
    }

    const ULONG actualBytes = static_cast<ULONG>(allocatedBytes);
    const ULONGLONG plan = dgx_oxygen_dma_plan(
        Engine,
        static_cast<ULONGLONG>(physicalBase.QuadPart),
        actualBytes,
        PeriodBytes);

    if ((plan & DGX_DMA_PLAN_VALID) == 0) {
        PortStream->FreePagesFromMdl(mdl);
        return STATUS_INVALID_PARAMETER;
    }

    Buffer->Mdl = mdl;
    Buffer->PhysicalAddress = physicalBase;
    Buffer->BufferBytes = actualBytes;
    Buffer->PeriodBytes = PeriodBytes;
    Buffer->BufferCountDwordsMinusOne =
        static_cast<ULONG>((plan >> 24) & 0x00FFFFFFULL);
    Buffer->PeriodCountDwordsMinusOne =
        static_cast<ULONG>(plan & 0x00FFFFFFULL);
    Buffer->OffsetFromFirstPage = 0;
    Buffer->CacheType = MmCached;
    return STATUS_SUCCESS;
}

VOID DgxFreeContiguousDmaBuffer(
    PPORTWAVERTSTREAM PortStream,
    PDGX_WAVE_RT_DMA_BUFFER Buffer
)
{
    PAGED_CODE();

    if (PortStream == nullptr || Buffer == nullptr) {
        return;
    }

    if (Buffer->Mdl != nullptr) {
        PortStream->FreePagesFromMdl(Buffer->Mdl);
    }

    RtlZeroMemory(Buffer, sizeof(*Buffer));
}
