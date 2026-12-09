#include <ntddk.h>
#include <portcls.h>

#include "../port_io/oxygen_port_io.h"
#include "wavert_miniport.h"
#include "dgx_adapter_context.h"

namespace {

constexpr ULONG kMaximumMiniports = 3; // render, capture, topology

PDGX_ADAPTER_CONTEXT GetDeviceContext(PDEVICE_OBJECT DeviceObject)
{
    auto* extension = static_cast<PUCHAR>(DeviceObject->DeviceExtension);
    return reinterpret_cast<PDGX_ADAPTER_CONTEXT>(
        extension + PORT_CLASS_DEVICE_EXTENSION_SIZE);
}

// Read the bounded project-owned setting during device start only.
ULONG DgxReadSetting(PCWSTR Name, ULONG Default, ULONG Maximum)
{
    if (KeGetCurrentIrql() != PASSIVE_LEVEL) return Default;
    UNICODE_STRING path = RTL_CONSTANT_STRING(L"\\Registry\\Machine\\SOFTWARE\\code34\\XonarDgxRust");
    UNICODE_STRING name;
    RtlInitUnicodeString(&name, Name);
    OBJECT_ATTRIBUTES attributes;
    InitializeObjectAttributes(&attributes, &path, OBJ_CASE_INSENSITIVE | OBJ_KERNEL_HANDLE, nullptr, nullptr);
    HANDLE key = nullptr;
    if (!NT_SUCCESS(ZwOpenKey(&key, KEY_QUERY_VALUE, &attributes))) return Default;
    alignas(KEY_VALUE_PARTIAL_INFORMATION) UCHAR bytes[FIELD_OFFSET(KEY_VALUE_PARTIAL_INFORMATION, Data) + sizeof(ULONG)] = {};
    ULONG returned = 0, mode = Default;
    const NTSTATUS status = ZwQueryValueKey(key, &name, KeyValuePartialInformation, bytes, sizeof(bytes), &returned);
    ZwClose(key);
    const auto* value = reinterpret_cast<const KEY_VALUE_PARTIAL_INFORMATION*>(bytes);
    if (NT_SUCCESS(status) && returned >= sizeof(bytes) && value->Type == REG_DWORD && value->DataLength == sizeof(mode)) {
        RtlCopyMemory(&mode, value->Data, sizeof(mode));
    }
    return mode <= Maximum ? mode : Default;
}

NTSTATUS DgxStartDevice(
    PDEVICE_OBJECT DeviceObject,
    PIRP Irp,
    PRESOURCELIST ResourceList)
{
    if (DeviceObject == nullptr || ResourceList == nullptr) {
        return STATUS_INVALID_PARAMETER;
    }

    PUCHAR portBase = nullptr;
    ULONG portLength = 0;
    NTSTATUS status = DgxFindBar0Port(ResourceList, &portBase, &portLength);
    if (!NT_SUCCESS(status)) {
        return status;
    }

    // The DGX has one controller interrupt source. Do not guess if PnP
    // presents no interrupt resource or an unexpected multi-vector layout.
    if (DgxGetInterruptCount(ResourceList) != 1) {
        return STATUS_DEVICE_CONFIGURATION_ERROR;
    }

    CM_PARTIAL_RESOURCE_DESCRIPTOR interruptDescriptor = {};
    status = DgxGetTranslatedInterrupt(ResourceList, 0, &interruptDescriptor);
    if (!NT_SUCCESS(status)) {
        return status;
    }

    if (interruptDescriptor.Type != CmResourceTypeInterrupt) {
        return STATUS_DEVICE_CONFIGURATION_ERROR;
    }

    auto* context = GetDeviceContext(DeviceObject);
    RtlZeroMemory(context, sizeof(*context));
    context->PortBase = portBase;
    context->HeadphoneMode = DgxReadSetting(L"HeadphoneMode", 0, 3);
    context->HeadphoneOutput = DgxReadSetting(L"HeadphoneOutput", 0, 1);
    context->DacBalance = DgxReadSetting(L"DacBalanceCode", 24, 48);
    context->MicGain = DgxReadSetting(L"MicGainCode", 24, 48);
    context->MicSource = DgxReadSetting(L"MicSource", 0, 1);
    context->PortLength = portLength;
    context->Interrupt = interruptDescriptor;
    context->DeviceObject = DeviceObject;
    context->PowerState = PowerDeviceD0;
    context->HardwareReady = FALSE;
    context->PowerManagementRegistered = FALSE;
    context->ResourcesValidated = TRUE;
    KeInitializeSpinLock(&context->RegisterLock);
    context->RunningChannels = 0;
    context->InterruptMask = 0;
    KeInitializeMutex(&context->StreamStateMutex, 0);
    context->RenderStreamActive = 0;
    context->CaptureStreamActive = 0;
    context->ActiveRenderStream = nullptr;
    context->ActiveCaptureStream = nullptr;

    // Register the WaveRT render/capture filters and initialize miniport resources.
    status = DgxInstallWaveFilter(DeviceObject, Irp, ResourceList, context);
    if (!NT_SUCCESS(status)) {
        context->ResourcesValidated = FALSE;
        return status;
    }

    return STATUS_SUCCESS;
}

NTSTATUS DgxAddDevice(
    PDRIVER_OBJECT DriverObject,
    PDEVICE_OBJECT PhysicalDeviceObject)
{
    return PcAddAdapterDevice(
        DriverObject,
        PhysicalDeviceObject,
        DgxStartDevice,
        kMaximumMiniports,
        PORT_CLASS_DEVICE_EXTENSION_SIZE + sizeof(DGX_ADAPTER_CONTEXT));
}

} // namespace

extern "C"
NTSTATUS DriverEntry(
    PDRIVER_OBJECT DriverObject,
    PUNICODE_STRING RegistryPath)
{
    return PcInitializeAdapterDriver(DriverObject, RegistryPath, DgxAddDevice);
}
