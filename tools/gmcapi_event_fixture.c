/* CPU-only oracle: real NVIDIA payloads and extracted GA102 HAL bodies.
 * Mock device primitives never access a GPU. */
#include <stdio.h>
#include <stddef.h>
#include "nvtypes.h"
#include "nvmisc.h"
#include "rmgspseq.h"
#include "dev_falcon_v4.h"
#include "dev_fbif_v4.h"
#include "dev_falcon_second_pri.h"
typedef int NV_STATUS;
typedef NvU64 RmPhysAddr;
typedef struct { NvU32 fbifBase; } KernelFalcon;
typedef KernelFalcon KernelGsp;
typedef struct { int unused; } OBJGPU;
#define NV_OK 0
#define NV_ASSERT_OK_OR_RETURN(expr) do { int s=(expr); if (s) return s; } while(0)
#define NV_CHECK_OK_OR_RETURN(level, expr) NV_ASSERT_OK_OR_RETURN(expr)
#define NV_PRINTF(level, ...) fprintf(stderr, __VA_ARGS__)
#define staticCast(p, type) ((type *)(p))
#define FLCN_DMA_POLL_QUEUE_NOT_FULL 0
#define FLCN_DMA_POLL_ENGINE_IDLE 1
#define FLCN_BLK_ALIGNMENT 256
#define FLCN_DMEM_VA_INVALID 0xffffffff
#define GPU_TIMEOUT_DEFAULT 0
#define GPU_REG_RD32(g, r) ((void)(g), (void)(r), 0u)
#define GPU_REG_WR32(g, r, v) write_reg((r),(v))
static int trace_count;
static void write_reg(NvU32 reg, NvU32 value) {
    if (reg == 0x40) return; /* mailbox restored during resume in the Rust path */
    printf("%s[%u,%u]", trace_count++ ? "," : "", reg, value);
}
#define kflcnRegWrite_HAL(g, f, r, v) write_reg((r),(v))
#define kflcnRegRead_HAL(g, f, r) ((void)(g), (void)(f), (void)(r), 0u)
#define kflcnRiscvRegWrite_HAL(g, f, r, v) write_reg(0x1000+(r),(v))
#define kflcnReset_HAL(g, f) (0)
#define kflcnDisableCtxReq_HAL(g, f) ((void)0)
#define kflcnStartCpu_HAL(g, f) ((void)0)
#define kflcnWaitForHalt_HAL(g, f, t, flags) (0)
#define kgspWaitForProcessorSuspend_HAL(g, k, process) (0)
#define kgspExecuteCoreResume_HAL(g, k) (0)
static NV_STATUS s_dmaPoll_GA102(OBJGPU *g, KernelFalcon *f, int mode) {
    (void)g; (void)f; (void)mode; return 0;
}
#include "vendor_event_bodies.inc"

_Static_assert(sizeof(GspLoadExecGenericBootloaderParams)==112,"generic size");
_Static_assert(sizeof(GspLoadExecHsBinaryParams)==80,"HS size");
_Static_assert(sizeof(RM_FLCN_BL_DMEM_DESC)==84,"descriptor size");
static void hex(const void *p, size_t n) {
    for (size_t i=0;i<n;i++) printf("%02x", ((const unsigned char *)p)[i]);
}
int main(void) {
    GspLoadExecGenericBootloaderParams g={0};
    g.dmemDesc.ctxDma=7;
    g.dmemDesc.signature[0]=0x12345678;
    g.dmemDescSize=sizeof(g.dmemDesc);
    g.addrSpace=1; g.cpuCacheAttrib=1;
    printf("{\"generic_hex\":\""); hex(&g,sizeof(g));
    printf("\",\"hs\":[");
    for (unsigned mode=0;mode<2;mode++) {
        GspLoadExecHsBinaryParams h={0};
        h.imemPhysAddr=0x123456780000ull;
        h.dmemPhysAddr=0x167890ab0000ull;
        h.ucodeImemVA=0x200; h.ucodeImemPA=0x100; h.ucodeImemSize=0x200;
        h.ucodeDmemVA=mode?0x1000:0xffffffff;
        h.ucodeDmemPA=0x300; h.ucodeDmemSize=0x100;
        h.hsSigDmemAddr=0x78; h.engineIdMask=0x1234; h.ucodeId=0x123;
        printf("%s{\"hex\":\"",mode?",":""); hex(&h,sizeof(h)); printf("\",\"trace\":[");
        KernelGsp k={.fbifBase=0x600}; OBJGPU gpu={0}; trace_count=0;
        if(kgspLoadAndExecuteHsBinary_GA102(&gpu,&k,&h)) return 1;
        printf("]}");
    }
    printf("]}\n");
    return 0;
}
