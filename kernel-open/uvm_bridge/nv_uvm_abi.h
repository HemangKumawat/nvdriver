/* SPDX-License-Identifier: MIT */
/* Self-contained RM<->UVM C ABI declarations for nvidia_rs_uvm_bridge.ko.
 * Type names, struct tags, field types, and function prototypes match the Linux
 * kernel ABI expected by stock nvidia-uvm.ko, enabling exact CONFIG_MODVERSIONS
 * genksyms CRC conformance without requiring external headers.
 *
 * Two ABI profiles are supported (NV_RS_UVM_ABI):
 *   580 (default) - stock 580.178.04, the reference driver in version.mk.
 *   620           - stock 620.85.02 (`common/inc/nv_uvm_types.h`,
 *                   `nv_uvm_interface.h`, `nv_uvm_user_types.h`). 620 grew
 *                   UvmGpuInfo, UvmGpuMemoryInfo, UvmGpuChannelInstanceInfo,
 *                   UvmGpuP2PCapsParams, UvmGpuCopyEngineCaps, UvmPlatformInfo,
 *                   UvmGpuConfComputeCaps and UvmPmaStatistics, which moves the
 *                   CRCs of the nine entry points that expose them.
 * Select it with `make uvm-bridge NV_RS_UVM_ABI=620`, pointing
 * UVM_CONFORMANCE_ARGS at the 620 modules (`--stock-uvm-ko <nvidia-uvm.ko>
 * --stock-nvidia-ko <nvidia.ko> --expected-symbol-count 79`). Nothing changes
 * for 580, which stays the default.
 *
 * NOTE: nvidia_rs.ko's Rust side (src/nvidia/src/uvm/interface_abi.rs) mirrors
 * these layouts under `--cfg nv_rs_uvm_abi_620`, which utils.mk adds for
 * `NV_RS_UVM_ABI=620`, so build both modules from one
 * `make ... NV_RS_UVM_ABI=620` invocation.
 *
 * Values this driver does not derive yet are left clear: DupMemory's
 * `fabricmem`, the CE `scrub` bit, `bar1PcieAtomics` and
 * `flaWindowForCpuMemNode`. RetainChannel's `workSubmissionOffset` cannot be
 * left clear the way the others can: 620's UVM dereferences it whenever it
 * rings a doorbell (uvm_ampere_host.c:141, uvm_blackwell_host.c:421-437), so
 * the 620 bridge refuses `nvUvmInterfaceRetainChannel` with
 * NV_ERR_NOT_SUPPORTED rather than report success with a NULL the stock runtime
 * will follow. The 620 profile is limited to channels it allocates itself until
 * that pointer can be derived from the 620 host files; 620 has no Volta host
 * path, so the V100 reference target is unaffected either way.
 *
 * The 620 fields above are the same in 620.73.04 (target/ref/ogkm,
 * common/inc/nv_uvm_types.h): `fabricmem`, the work-submission token trio,
 * UVM_GPU_CHANNEL_MAX_RESOURCES 14 and the CE `scrub` bit, so "620" here is not
 * pinned to a single point release. What the CRC gate proves is narrower than
 * that: conformance to the exact stock modules it is run against, so run it
 * against the nvidia-uvm.ko this profile will be paired with. */
#ifndef _NV_RS_UVM_ABI_H_
#define _NV_RS_UVM_ABI_H_

#ifndef NV_RS_UVM_ABI
#define NV_RS_UVM_ABI 580
#endif

#if NV_RS_UVM_ABI != 580 && NV_RS_UVM_ABI != 620
#error "NV_RS_UVM_ABI must be 580 (reference driver) or 620 (stock 620.85.02)"
#endif

#if NV_RS_UVM_ABI >= 620
/* UvmGpuPlatformInfo (used only by nvUvmInterfaceRegisterGpu) holds a
 * `struct pci_dev *`. Stock 620.85.02 reaches nv_uvm_interface.h through
 * nv-linux.h, which mentions that pointer type before <linux/pci.h> defines the
 * struct, so genksyms names the type instead of inlining its body and
 * RegisterGpu hashes to 0xf220b7c3. Including <linux/irq.h> first reproduces
 * exactly that type shape; dropping it hashes to 0x7244dee2 instead. */
#include <linux/irq.h>
#endif

#include <linux/utsname.h>
#include <linux/kernel.h>
#include <linux/module.h>
#include <linux/kmod.h>
#include <linux/mm.h>
#include <linux/init.h>
#include <linux/types.h>
#include <linux/errno.h>
#include <linux/list.h>
#include <linux/stddef.h>
#include <linux/wait.h>
#include <linux/string.h>
#include <linux/ctype.h>
#include <linux/console.h>
#include <linux/cpufreq.h>
#include <linux/slab.h>
#include <linux/vmalloc.h>
#include <linux/poll.h>
#include <linux/delay.h>
#include <linux/sched.h>
#include <linux/random.h>
#include <linux/dma-buf.h>
#include <drm/drm_device.h>
#include <drm/drm_drv.h>
#include <drm/drm_gem.h>
#include <linux/sched/signal.h>
#include <linux/sched/task.h>
#include <linux/moduleparam.h>
#include <linux/pci.h>
#include <linux/interrupt.h>
#include <linux/timer.h>
#include <linux/file.h>
#include <linux/rbtree.h>
#include <linux/cpu.h>
#include <linux/pm_runtime.h>
#include <linux/fdtable.h>
#include <linux/time.h>
#include <linux/memremap.h>
#include <linux/vgaarb.h>
#include <linux/pagemap.h>
#include <linux/dma-mapping.h>
#include <linux/dma-map-ops.h>
#include <linux/scatterlist.h>
#include <linux/completion.h>
#include <linux/highmem.h>
#include <linux/nodemask.h>
#include <linux/memory.h>
#include <linux/workqueue.h>
#include <linux/efi.h>
#include <linux/fb.h>
#include <linux/screen_info.h>
#include <linux/notifier.h>
#include <linux/i2c.h>
#include <linux/acpi.h>
#include <linux/platform_device.h>
#include <linux/mutex.h>
#include <linux/reset.h>
#include <linux/gpio.h>
/* <linux/of_gpio.h> is gone from current headers (absent in 7.3, present in
 * older trees); the legacy OF GPIO helpers live in <linux/gpio/consumer.h>.
 * Probe instead of guessing a version, so distro backports keep working. */
#if __has_include(<linux/of_gpio.h>)
#include <linux/of_gpio.h>
#else
#include <linux/gpio/consumer.h>
#endif
#include <linux/of_device.h>
#include <linux/of_platform.h>
#include <linux/interconnect.h>
#include <linux/clk.h>
#include <linux/clk-provider.h>

typedef unsigned char      NvV8;
typedef unsigned char      NvU8;
typedef signed char        NvS8;
typedef unsigned short int NvV16;
typedef unsigned short int NvU16;
typedef signed short int   NvS16;
typedef unsigned int       NvV32;
typedef unsigned int       NvU32;
typedef signed int         NvS32;
typedef unsigned long long NvU64;
typedef signed long long   NvS64;

typedef NvU32  NvHandle;
typedef NvU8   NvBool;
typedef void  *NvP64;
typedef NvU64  NvUPtr;
typedef NvS64  NvSPtr;
typedef NvU64  NvLength;
typedef NvU32  NV_STATUS;

#define NV_OK                    0x00000000U
#define NV_ERR_IN_USE            0x00000017U
#define NV_ERR_INVALID_ARGUMENT  0x0000001fU
#define NV_ERR_NOT_SUPPORTED     0x00000056U

#define NV_UUID_LEN 16
typedef struct nv_uuid {
	NvU8 uuid[NV_UUID_LEN];
} NvUuid;

typedef NvUuid NvSystemUuid;
typedef NvUuid NvProcessorUuid;

typedef volatile struct NvNotificationRec {
	struct {
		NvU32 nanoseconds[2];
	} timeStamp;
	NvV32 info32;
	NvV16 info16;
	NvV16 status;
} NvNotification;

typedef enum {
	UVM_VIRT_MODE_NONE = 0,
	UVM_VIRT_MODE_LEGACY = 1,
	UVM_VIRT_MODE_SRIOV_HEAVY = 2,
	UVM_VIRT_MODE_SRIOV_STANDARD = 3,
	UVM_VIRT_MODE_COUNT = 4,
} UVM_VIRT_MODE;

typedef enum {
	UvmGpuMappingTypeDefault = 0,
	UvmGpuMappingTypeReadWriteAtomic = 1,
	UvmGpuMappingTypeReadWrite = 2,
	UvmGpuMappingTypeReadOnly = 3,
	UvmGpuMappingTypeCount = 4
} UvmGpuMappingType;

typedef enum {
	UvmGpuCachingTypeDefault = 0,
	UvmGpuCachingTypeForceUncached = 1,
	UvmGpuCachingTypeForceCached = 2,
	UvmGpuCachingTypeCount = 3
} UvmGpuCachingType;

typedef enum {
	UvmGpuFormatTypeDefault = 0,
	UvmGpuFormatTypeBlockLinear = 1,
	UvmGpuFormatTypeCount = 2
} UvmGpuFormatType;

typedef enum {
	UvmGpuFormatElementBitsDefault = 0,
	UvmGpuFormatElementBits8 = 1,
	UvmGpuFormatElementBits16 = 2,
	UvmGpuFormatElementBits32 = 4,
	UvmGpuFormatElementBits64 = 5,
	UvmGpuFormatElementBits128 = 6,
	UvmGpuFormatElementBitsCount = 7
} UvmGpuFormatElementBits;

typedef enum {
	UvmGpuCompressionTypeDefault = 0,
	UvmGpuCompressionTypeEnabledNoPlc = 1,
	UvmGpuCompressionTypeCount = 2
} UvmGpuCompressionType;

#if NV_RS_UVM_ABI >= 620
/* 620.85.02 nv_uvm_user_types.h: localized per-uGPU frame counters. */
#define UVM_PMA_MAX_LOCALIZED_REGION_COUNT 2
#endif

typedef struct UvmPmaStatistics_tag {
	volatile NvU64 numPages2m;
	volatile NvU64 numFreePages64k;
	volatile NvU64 numFreePages2m;
	volatile NvU64 numPages2mProtected;
	volatile NvU64 numFreePages64kProtected;
	volatile NvU64 numFreePages2mProtected;
#if NV_RS_UVM_ABI >= 620
	volatile NvU64 numPages2mLocalizable[UVM_PMA_MAX_LOCALIZED_REGION_COUNT];
	volatile NvU64 numFreePages64kLocalizable[UVM_PMA_MAX_LOCALIZED_REGION_COUNT];
	volatile NvU64 numFreePages2mLocalizable[UVM_PMA_MAX_LOCALIZED_REGION_COUNT];
#endif
} UvmPmaStatistics;

typedef enum {
	UVM_ACCESS_COUNTER_GRANULARITY_64K = 1,
	UVM_ACCESS_COUNTER_GRANULARITY_2M  = 2,
	UVM_ACCESS_COUNTER_GRANULARITY_16M = 3,
	UVM_ACCESS_COUNTER_GRANULARITY_16G = 4,
} UVM_ACCESS_COUNTER_GRANULARITY;

typedef unsigned long long UvmGpuPointer;

typedef struct uvmGpuSession_tag       *uvmGpuSessionHandle;
typedef struct uvmGpuDevice_tag        *uvmGpuDeviceHandle;
typedef struct uvmGpuAddressSpace_tag  *uvmGpuAddressSpaceHandle;
typedef struct uvmGpuTsg_tag           *uvmGpuTsgHandle;
typedef struct uvmGpuChannel_tag       *uvmGpuChannelHandle;
typedef struct uvmGpuCopyEngine_tag    *uvmGpuCopyEngineHandle;

typedef struct UvmGpuMemoryInfo_tag {
	NvU32 kind;
	NvBool sysmem;
	NvBool egm;
#if NV_RS_UVM_ABI >= 620
	NvBool fabricmem;
#endif
	NvBool deviceDescendant;
	NvU64 pageSize;
	NvBool contig;
	NvU64 physAddr;
	NvU64 size;
	NvProcessorUuid uuid;
} UvmGpuMemoryInfo;

typedef struct UvmGpuChannelResourceInfo_tag {
	NvP64 resourceDescriptor;
	NvU32 resourceId;
	NvU64 alignment;
	UvmGpuMemoryInfo resourceInfo;
} UvmGpuChannelResourceInfo;

typedef struct UvmGpuPagingChannelInfo_tag {
	NvNotification *shadowErrorNotifier;
} UvmGpuPagingChannelInfo;

typedef enum {
	UVM_GPU_CHANNEL_ENGINE_TYPE_GR = 1,
	UVM_GPU_CHANNEL_ENGINE_TYPE_CE = 2,
	UVM_GPU_CHANNEL_ENGINE_TYPE_SEC2 = 3,
} UVM_GPU_CHANNEL_ENGINE_TYPE;

#if NV_RS_UVM_ABI >= 620
#define UVM_GPU_CHANNEL_MAX_RESOURCES 14
#else
#define UVM_GPU_CHANNEL_MAX_RESOURCES 13
#endif
typedef struct UvmGpuChannelInstanceInfo_tag {
	NvU64 base;
	NvBool sysmem;
	NvU32 runlistId;
	NvU32 chId;
	NvBool bInSubctx;
	NvU32 subctxId;
	NvBool bTsgChannel;
	NvU32 tsgId;
	NvU32 tsgMaxSubctxCount;
	UvmGpuChannelResourceInfo resourceInfo[UVM_GPU_CHANNEL_MAX_RESOURCES];
	NvU32 resourceCount;
	NvU32 channelEngineType;
	NvU32 clearFaultedToken;
	volatile NvU32 *pChramChannelRegister;
#if NV_RS_UVM_ABI >= 620
	/* 620.85.02 replaced the 580 pRunlistPRIBaseRegister with the doorbell
	 * mapping, the (deprecated) token and the live token location. */
	volatile NvU32 *workSubmissionOffset;
	NvU32 workSubmissionToken;
	volatile NvU32 *pWorkSubmissionToken;
#else
	volatile NvU32 *pRunlistPRIBaseRegister;
#endif
	NvU32 smcEngineId;
	NvU32 smcEngineVeIdOffset;
} UvmGpuChannelInstanceInfo;

typedef struct UvmGpuChannelResourceBindParams_tag {
	NvU32 resourceId;
	NvU64 resourceVa;
} UvmGpuChannelResourceBindParams;

typedef struct UvmGpuChannelInfo_tag {
	volatile unsigned *gpGet;
	volatile unsigned *gpPut;
	UvmGpuPointer     *gpFifoEntries;
	unsigned           numGpFifoEntries;
	unsigned           channelClassNum;
	NvNotification    *errorNotifier;
	NvNotification    *keyRotationNotifier;
	NvU32              hwRunlistId;
	NvU32              hwChannelId;
	volatile unsigned *dummyBar1Mapping;
	volatile NvU32    *workSubmissionOffset;
	NvU32              workSubmissionToken;
	volatile NvU32    *pWorkSubmissionToken;
	NvU64              gpFifoGpuVa;
	NvU64              gpPutGpuVa;
	NvU64              gpGetGpuVa;
	NvU64              workSubmissionOffsetGpuVa;
} UvmGpuChannelInfo;

typedef enum {
	UVM_BUFFER_LOCATION_DEFAULT = 0,
	UVM_BUFFER_LOCATION_SYS  = 1,
	UVM_BUFFER_LOCATION_VID  = 2,
} UVM_BUFFER_LOCATION;

typedef struct UvmGpuTsgAllocParams_tag {
	NvU32 engineType;
	NvU32 engineIndex;
} UvmGpuTsgAllocParams;

typedef struct UvmGpuChannelAllocParams_tag {
	NvU32 numGpFifoEntries;
	NvU32 gpFifoLoc;
	NvU32 gpPutLoc;
} UvmGpuChannelAllocParams;

typedef struct UvmGpuPagingChannelAllocParams_tag {
	NvU32 engineIndex;
} UvmGpuPagingChannelAllocParams;

#define UVM_COPY_ENGINE_COUNT_MAX 64
typedef struct {
	NvBool supported:1;
	NvBool grce:1;
	NvBool shared:1;
	NvBool sysmemRead:1;
	NvBool sysmemWrite:1;
	NvBool sysmem:1;
	NvBool nvlinkP2p:1;
	NvBool p2p:1;
	NvBool secure:1;
#if NV_RS_UVM_ABI >= 620
	/* 620.85.02 added the fast-scrub capability bit. */
	NvBool scrub:1;
#endif
	NvU32 cePceMask;
} UvmGpuCopyEngineCaps;

typedef struct UvmGpuCopyEnginesCaps_tag {
	UvmGpuCopyEngineCaps copyEngineCaps[UVM_COPY_ENGINE_COUNT_MAX];
} UvmGpuCopyEnginesCaps;

typedef enum {
	UVM_LINK_TYPE_NONE,
	UVM_LINK_TYPE_PCIE,
	UVM_LINK_TYPE_NVLINK_1,
	UVM_LINK_TYPE_NVLINK_2,
	UVM_LINK_TYPE_NVLINK_3,
	UVM_LINK_TYPE_NVLINK_4,
	UVM_LINK_TYPE_NVLINK_5,
	UVM_LINK_TYPE_C2C,
} UVM_LINK_TYPE;

typedef struct UvmGpuCaps_tag {
	NvBool numaEnabled;
	NvU32  numaNodeId;
} UvmGpuCaps;

typedef struct UvmGpuAddressSpaceInfo_tag {
	NvU64           bigPageSize;
	NvBool          atsEnabled;
	volatile NvU32 *time0Offset;
	volatile NvU32 *time1Offset;
	NvU32           maxSubctxCount;
	NvBool          smcEnabled;
	NvU32           smcSwizzId;
	NvU32           smcGpcCount;
} UvmGpuAddressSpaceInfo;

typedef struct UvmGpuAllocInfo_tag {
	NvU64    gpuPhysOffset;
	NvU64    pageSize;
	NvU64    alignment;
	NvBool   bContiguousPhysAlloc;
	NvBool   bMemGrowsDown;
	NvBool   bPersistentVidmem;
	NvHandle hPhysHandle;
	NvBool   bUnprotected;
} UvmGpuAllocInfo;

typedef struct UvmGpuExternalMappingInfo_tag {
	UvmGpuCachingType cachingType;
	UvmGpuMappingType mappingType;
	UvmGpuFormatType formatType;
	UvmGpuFormatElementBits elementBits;
	UvmGpuCompressionType compressionType;
	NvU64 pteBufferSize;
	NvU64 mappingPageSize;
	NvU64 *pteBuffer;
	NvU64 numWrittenPtes;
	NvU64 numRemainingPtes;
	NvU32 pteSize;
	NvBool bNeedL2InvalidateAtUnmap;
} UvmGpuExternalMappingInfo;

typedef struct UvmGpuExternalPhysAddrInfo_tag {
	UvmGpuMappingType mappingType;
	NvU64 physAddrBufferSize;
	NvU64 mappingPageSize;
	NvU64 *physAddrBuffer;
	NvU64 numWrittenPhysAddrs;
	NvU64 numRemainingPhysAddrs;
} UvmGpuExternalPhysAddrInfo;

typedef struct UvmGpuP2PCapsParams_tag {
	NvU32 peerIds[2];
	NvU32 egmPeerIds[2];
	NvU32 p2pLink;
	NvU32 optimalNvlinkWriteCEs[2];
	NvU32 totalLinkLineRateMBps;
	NvU64 bar1DmaAddress[2];
	NvU64 bar1DmaSize[2];
#if NV_RS_UVM_ABI >= 620
	/* 620.85.02: PCIe atomics on the peer's BAR1, one flag per GPU. */
	NvBool bar1PcieAtomics[2];
#endif
} UvmGpuP2PCapsParams;

typedef struct UvmPlatformInfo_tag {
	NvBool atsSupported;
#if NV_RS_UVM_ABI >= 620
	NvBool nonAtsDevicePresent;
#endif
	NvBool confComputingEnabled;
#if NV_RS_UVM_ABI >= 620
	NvBool tdispEnabled;
	NvBool cdmmEnabled;
#endif
} UvmPlatformInfo;

typedef struct UvmGpuClientInfo_tag {
	NvHandle hClient;
	NvHandle hSmcPartRef;
} UvmGpuClientInfo;

typedef struct UvmGpuConfComputeCaps_tag {
	NvBool bConfComputingEnabled;
	NvBool bKeyRotationEnabled;
#if NV_RS_UVM_ABI >= 620
	/* 620.85.02: baremetal secure AI mode. */
	NvBool bmsaiEnabled;
#endif
} UvmGpuConfComputeCaps;

#define UVM_GPU_NAME_LENGTH 0x40
typedef struct UvmGpuInfo_tag {
	char name[UVM_GPU_NAME_LENGTH];
	NvProcessorUuid uuid;
	NvU32 gpuArch;
	NvU32 gpuImplementation;
	NvU32 hostClass;
	NvU32 ceClass;
	NvU32 computeClass;
	NvBool gpuInTcc;
	NvU32 subdeviceCount;
	NvU32 virtMode;
	NvBool isSimulated;
	NvU32 gpcCount;
	NvU32 maxGpcCount;
	NvU32 tpcCount;
	NvU32 maxTpcPerGpcCount;
	NvU32 accessCntrBufferCount;
	NvBool smcEnabled;
	NvU32 smcSwizzId;
	UvmGpuClientInfo smcUserClientInfo;
	UvmGpuConfComputeCaps gpuConfComputeCaps;
	NvU32 sysmemLink;
	NvU32 sysmemLinkRateMBps;
	NvU64 systemMemoryWindowStart;
	NvU64 systemMemoryWindowSize;
	NvBool connectedToSwitch;
	NvU64 nvswitchMemoryWindowStart;
	NvBool egmEnabled;
	NvU8 egmPeerId;
	NvU64 egmBaseAddr;
	NvU64 nvswitchEgmMemoryWindowStart;
	NvBool atsSupport;
	NvBool nonPasidAtsSupport;
	NvBool cdmmEnabled;
	NvBool nvlDirectConnect;
	NvU64 nvlDirectConnectMemoryWindowStart;
#if NV_RS_UVM_ABI >= 620
	/* 620.85.02 tail: zero-FB (iGPU) detection and the FLA window for CPU
	 * memory nodes. */
	NvBool gpuArchIsZeroFb;
	struct {
		NvBool bSupported;
		NvU64 flaStart;
		NvU64 flaSize;
		NvU64 dmaAddrBase;
		NvBool bIdentityDmaMap;
	} flaWindowForCpuMemNode;
#endif
} UvmGpuInfo;

typedef struct UvmGpuFbInfo_tag {
	NvU64 maxAllocatableAddress;
	NvU32 heapSize;
	NvU32 reservedHeapSize;
	NvBool bZeroFb;
	NvU64 maxVidmemPageSize;
	NvBool bStaticBar1Enabled;
	NvBool bStaticBar1WriteCombined;
	NvU64 staticBar1StartOffset;
	NvU64 staticBar1Size;
	NvU32 heapStart;
} UvmGpuFbInfo;

typedef struct UvmGpuEccInfo_tag {
	unsigned eccMask;
	unsigned eccOffset;
	void    *eccReadLocation;
	NvBool  *eccErrorNotifier;
	NvBool   bEccEnabled;
} UvmGpuEccInfo;

typedef struct UvmGpuNvlinkInfo_tag {
	unsigned nvlinkMask;
	unsigned nvlinkOffset;
	void    *nvlinkReadLocation;
	NvBool  *nvlinkErrorNotifier;
	NvBool   bNvlinkRecoveryEnabled;
} UvmGpuNvlinkInfo;

typedef struct UvmPmaAllocationOptions_tag {
	NvU32 flags;
	NvU32 minimumSpeed;
	NvU64 physBegin, physEnd;
	NvU32 regionId;
	NvU64 alignment;
	NvLength numPagesAllocated;
	NvU32 resultFlags;
} UvmPmaAllocationOptions;

typedef NV_STATUS (*uvmEventSuspend_t)(void);
typedef NV_STATUS (*uvmEventResume_t)(void);
typedef NV_STATUS (*uvmEventStartDevice_t)(const NvProcessorUuid *pGpuUuidStruct);
typedef NV_STATUS (*uvmEventStopDevice_t)(const NvProcessorUuid *pGpuUuidStruct);
typedef NV_STATUS (*uvmEventIsrTopHalf_t)(const NvProcessorUuid *pGpuUuidStruct);
typedef NV_STATUS (*uvmEventDrainP2P_t)(const NvProcessorUuid *pGpuUuidStruct);
typedef NV_STATUS (*uvmEventResumeP2P_t)(const NvProcessorUuid *pGpuUuidStruct);

struct UvmOpsUvmEvents {
	uvmEventSuspend_t     suspend;
	uvmEventResume_t      resume;
	uvmEventStartDevice_t startDevice;
	uvmEventStopDevice_t  stopDevice;
	uvmEventIsrTopHalf_t  isrTopHalf;
	uvmEventDrainP2P_t    drainP2P;
	uvmEventResumeP2P_t   resumeP2P;
};

#define UVM_CSL_SIGN_AUTH_TAG_SIZE_BYTES 32
#define UVM_CSL_CRYPT_AUTH_TAG_SIZE_BYTES 16
typedef union UvmFaultMetadataPacket_tag {
	struct {
		NvU8   authTag[UVM_CSL_CRYPT_AUTH_TAG_SIZE_BYTES];
		NvBool valid;
	};
	NvU8 _padding[32];
} UvmFaultMetadataPacket;

struct ccslContext_t;
typedef struct UvmCslContext_tag {
	struct ccslContext_t *ctx;
	void *nvidia_stack;
} UvmCslContext;

struct Device;
typedef struct UvmGpuFaultInfo_tag {
	struct {
		volatile NvU32 *pFaultBufferGet;
		volatile NvU32 *pFaultBufferPut;
		volatile NvU32 *pFaultBufferInfo;
		volatile NvU32 *pPmcIntr;
		volatile NvU32 *pPmcIntrEnSet;
		volatile NvU32 *pPmcIntrEnClear;
		volatile NvU32 *pPrefetchCtrl;
		NvU32 replayableFaultMask;
		void *bufferAddress;
		NvU32 bufferSize;
		UvmFaultMetadataPacket *bufferMetadata;
		UvmCslContext cslCtx;
	} replayable;
	struct {
		void *shadowBufferAddress;
		void *shadowBufferContext;
		NvU32 bufferSize;
		void *isr_sp;
		void *isr_bh_sp;
		volatile NvU32 *pFaultBufferPut;
		NvU32 shadowBufferGet;
		UvmFaultMetadataPacket *shadowBufferMetadata;
	} nonReplayable;
	NvHandle faultBufferHandle;
	struct Device *pDevice;
} UvmGpuFaultInfo;

struct gpuDevice;
typedef struct UvmGpuPagingChannel_tag {
	struct gpuDevice *device;
	NvNotification   *errorNotifier;
	NvHandle          channelHandle;
	NvHandle          errorNotifierHandle;
	void             *pushStreamSp;
	struct Device    *pDevice;
} UvmGpuPagingChannel, *UvmGpuPagingChannelHandle;

typedef struct UvmGpuAccessCntrInfo_tag {
	volatile NvU32 *pAccessCntrBufferGet;
	volatile NvU32 *pAccessCntrBufferPut;
	volatile NvU32 *pAccessCntrBufferFull;
	volatile NvU32 *pHubIntr;
	volatile NvU32 *pHubIntrEnSet;
	volatile NvU32 *pHubIntrEnClear;
	NvU32 accessCounterMask;
	void *bufferAddress;
	NvU32 bufferSize;
	NvHandle accessCntrBufferHandle;
} UvmGpuAccessCntrInfo;

typedef struct UvmGpuAccessCntrConfig_tag {
	NvU32 granularity;
	NvU32 threshold;
} UvmGpuAccessCntrConfig;

/* 620.73.04 nv_uvm_user_types.h / nv_uvm_types.h (seen in ../nvidia-open-620.73.04) */
typedef enum {
	UVM_ACCESS_BITS_DUMP_MODE_AGGREGATE = 0,
	UVM_ACCESS_BITS_DUMP_MODE_DIFF = 1,
	UVM_ACCESS_BITS_DUMP_MODE_CURRENT = 2,
} UVM_ACCESS_BITS_DUMP_MODE;

typedef struct UvmGpuAccessBitsBufferAlloc_tag {
	NvHandle accessBitsBufferHandle;
	NvBool bDirtyBits;
	NvU32 granularity;
	NvU64 enabledMask[64] __attribute__((aligned(8)));
	NvU64 currentBits[64] __attribute__((aligned(8)));
} UvmGpuAccessBitsBufferAlloc;

/* 620 struct UvmEventsLinux: field order differs from the 580 UvmOpsUvmEvents. */
struct UvmEventsLinux {
	uvmEventIsrTopHalf_t isrTopHalf;
	uvmEventSuspend_t    suspend;
	uvmEventResume_t     resume;
	uvmEventDrainP2P_t   drainP2P;
	uvmEventResumeP2P_t  resumeP2P;
};

typedef enum UvmPmaGpuMemoryType_tag {
	UVM_PMA_GPU_MEMORY_TYPE_UNPROTECTED = 0,
	UVM_PMA_GPU_MEMORY_TYPE_PROTECTED   = 1
} UVM_PMA_GPU_MEMORY_TYPE;

typedef struct UvmCslIv {
	NvU8 iv[12];
	NvU8 fresh;
} UvmCslIv;

typedef enum UvmCslOperation {
	UVM_CSL_OPERATION_ENCRYPT,
	UVM_CSL_OPERATION_DECRYPT
} UvmCslOperation;

typedef struct {
	struct pci_dev *pci_dev;
	NvU64 dma_addressable_start;
	NvU64 dma_addressable_limit;
} UvmGpuPlatformInfo;

typedef NV_STATUS (*uvmPmaEvictPagesCallback)(void *callbackData,
					      NvU64 pageSize,
					      NvU64 *pPages,
					      NvU32 count,
					      NvU64 physBegin,
					      NvU64 physEnd,
					      UVM_PMA_GPU_MEMORY_TYPE mem_type);

typedef NV_STATUS (*uvmPmaEvictRangeCallback)(void *callbackData,
					      NvU64 physBegin,
					      NvU64 physEnd,
					      UVM_PMA_GPU_MEMORY_TYPE mem_type);

#endif /* _NV_RS_UVM_ABI_H_ */
