//! Complete clean-room GSP-RM RPC and async event wire-format codec & dispatch table.
//!
//! Covers all 234 `NV_VGPU_MSG_FUNCTION_*` RPC opcodes (580.178.04 `0..=227` and 620.x `228..=233`)
//! and all 47 `NV_VGPU_MSG_EVENT_*` async event IDs (`0x1000..=0x102e`) defined in OpenRM
//! `src/nvidia/inc/kernel/vgpu/rpc_global_enums.h`.
//!
//! Wire header layout (`rpc_message_header_v`, 32 bytes, little-endian, matching `gsp_rpc.rs`):
//! - `+0x00`: `header_version` (`u32`, `0x03000000`)
//! - `+0x04`: `signature` (`u32`, `0x43505256` = `"VRPC"`)
//! - `+0x08`: `length` (`u32`, total message bytes including 32-byte header)
//! - `+0x0c`: `function` (`u32`, `NV_VGPU_MSG_FUNCTION_*` or `NV_VGPU_MSG_EVENT_*`)
//! - `+0x10`: `rpc_result` (`u32`, `NV_STATUS`)
//! - `+0x14`: `rpc_result_private` (`u32`)
//! - `+0x18`: `sequence` (`u32`)
//! - `+0x1c`: `spare` / `cpuRmGfid` (`u32`)

use crate::le::idx::put_u32;

/// `NV_VGPU_MSG_HEADER_VERSION_MAJOR_3` (`0x03000000`).
pub const RPC_HEADER_VERSION: u32 = 0x0300_0000;
/// `NV_VGPU_MSG_SIGNATURE_VALID` (`0x43505256` = ASCII `"VRPC"`).
pub const RPC_SIGNATURE: u32 = 0x4350_5256;
/// Size in bytes of `rpc_message_header_v` (32 bytes, matching `gsp_rpc::RPC_HEADER_BYTES`).
pub const RPC_HEADER_BYTES: usize = 32;

/// All `NV_VGPU_MSG_FUNCTION_*` RPC function IDs (R580 `0..=227` + R620 `228..=233`).
pub mod function {

    pub const NOP: u32 = 0;
    pub const SET_GUEST_SYSTEM_INFO: u32 = 1;
    pub const ALLOC_ROOT: u32 = 2;
    pub const ALLOC_DEVICE: u32 = 3;
    pub const ALLOC_MEMORY: u32 = 4;
    pub const ALLOC_CTX_DMA: u32 = 5;
    pub const ALLOC_CHANNEL_DMA: u32 = 6;
    pub const MAP_MEMORY: u32 = 7;
    pub const BIND_CTX_DMA: u32 = 8;
    pub const ALLOC_OBJECT: u32 = 9;
    pub const FREE: u32 = 10;
    pub const LOG: u32 = 11;
    pub const ALLOC_VIDMEM: u32 = 12;
    pub const UNMAP_MEMORY: u32 = 13;
    pub const MAP_MEMORY_DMA: u32 = 14;
    pub const UNMAP_MEMORY_DMA: u32 = 15;
    pub const GET_EDID: u32 = 16;
    pub const ALLOC_DISP_CHANNEL: u32 = 17;
    pub const ALLOC_DISP_OBJECT: u32 = 18;
    pub const ALLOC_SUBDEVICE: u32 = 19;
    pub const ALLOC_DYNAMIC_MEMORY: u32 = 20;
    pub const DUP_OBJECT: u32 = 21;
    pub const IDLE_CHANNELS: u32 = 22;
    pub const ALLOC_EVENT: u32 = 23;
    pub const SEND_EVENT: u32 = 24;
    pub const REMAPPER_CONTROL: u32 = 25;
    pub const DMA_CONTROL: u32 = 26;
    pub const DMA_FILL_PTE_MEM: u32 = 27;
    pub const MANAGE_HW_RESOURCE: u32 = 28;
    pub const BIND_ARBITRARY_CTX_DMA: u32 = 29;
    pub const CREATE_FB_SEGMENT: u32 = 30;
    pub const DESTROY_FB_SEGMENT: u32 = 31;
    pub const ALLOC_SHARE_DEVICE: u32 = 32;
    pub const DEFERRED_API_CONTROL: u32 = 33;
    pub const REMOVE_DEFERRED_API: u32 = 34;
    pub const SIM_ESCAPE_READ: u32 = 35;
    pub const SIM_ESCAPE_WRITE: u32 = 36;
    pub const SIM_MANAGE_DISPLAY_CONTEXT_DMA: u32 = 37;
    pub const FREE_VIDMEM_VIRT: u32 = 38;
    pub const PERF_GET_PSTATE_INFO: u32 = 39;
    pub const PERF_GET_PERFMON_SAMPLE: u32 = 40;
    pub const PERF_GET_VIRTUAL_PSTATE_INFO: u32 = 41;
    pub const PERF_GET_LEVEL_INFO: u32 = 42;
    pub const MAP_SEMA_MEMORY: u32 = 43;
    pub const UNMAP_SEMA_MEMORY: u32 = 44;
    pub const SET_SURFACE_PROPERTIES: u32 = 45;
    pub const CLEANUP_SURFACE: u32 = 46;
    pub const UNLOADING_GUEST_DRIVER: u32 = 47;
    pub const TDR_SET_TIMEOUT_STATE: u32 = 48;
    pub const SWITCH_TO_VGA: u32 = 49;
    pub const GPU_EXEC_REG_OPS: u32 = 50;
    pub const GET_STATIC_INFO: u32 = 51;
    pub const ALLOC_VIRTMEM: u32 = 52;
    pub const UPDATE_PDE_2: u32 = 53;
    pub const SET_PAGE_DIRECTORY: u32 = 54;
    pub const GET_STATIC_PSTATE_INFO: u32 = 55;
    pub const TRANSLATE_GUEST_GPU_PTES: u32 = 56;
    pub const RESERVED_57: u32 = 57;
    /// 620.85.02 renames it `RESERVED_58` (`rpc_global_enums.h`).
    pub const RESET_CURRENT_GR_CONTEXT: u32 = 58;
    pub const SET_SEMA_MEM_VALIDATION_STATE: u32 = 59;
    pub const GET_ENGINE_UTILIZATION: u32 = 60;
    pub const UPDATE_GPU_PDES: u32 = 61;
    pub const GET_ENCODER_CAPACITY: u32 = 62;
    pub const VGPU_PF_REG_READ32: u32 = 63;
    pub const SET_GUEST_SYSTEM_INFO_EXT: u32 = 64;
    pub const GET_GSP_STATIC_INFO: u32 = 65;
    pub const RMFS_INIT: u32 = 66;
    pub const RMFS_CLOSE_QUEUE: u32 = 67;
    pub const RMFS_CLEANUP: u32 = 68;
    pub const RMFS_TEST: u32 = 69;
    pub const UPDATE_BAR_PDE: u32 = 70;
    pub const CONTINUATION_RECORD: u32 = 71;
    pub const GSP_SET_SYSTEM_INFO: u32 = 72;
    pub const SET_REGISTRY: u32 = 73;
    pub const GSP_INIT_POST_OBJGPU: u32 = 74;
    pub const SUBDEV_EVENT_SET_NOTIFICATION: u32 = 75;
    pub const GSP_RM_CONTROL: u32 = 76;
    pub const GET_STATIC_INFO2: u32 = 77;
    pub const DUMP_PROTOBUF_COMPONENT: u32 = 78;
    pub const UNSET_PAGE_DIRECTORY: u32 = 79;
    pub const GET_CONSOLIDATED_STATIC_INFO: u32 = 80;
    pub const GMMU_REGISTER_FAULT_BUFFER: u32 = 81;
    pub const GMMU_UNREGISTER_FAULT_BUFFER: u32 = 82;
    pub const GMMU_REGISTER_CLIENT_SHADOW_FAULT_BUFFER: u32 = 83;
    pub const GMMU_UNREGISTER_CLIENT_SHADOW_FAULT_BUFFER: u32 = 84;
    pub const CTRL_SET_VGPU_FB_USAGE: u32 = 85;
    pub const CTRL_NVFBC_SW_SESSION_UPDATE_INFO: u32 = 86;
    pub const CTRL_NVENC_SW_SESSION_UPDATE_INFO: u32 = 87;
    pub const CTRL_RESET_CHANNEL: u32 = 88;
    pub const CTRL_RESET_ISOLATED_CHANNEL: u32 = 89;
    pub const CTRL_GPU_HANDLE_VF_PRI_FAULT: u32 = 90;
    pub const CTRL_CLK_GET_EXTENDED_INFO: u32 = 91;
    pub const CTRL_PERF_BOOST: u32 = 92;
    pub const CTRL_PERF_VPSTATES_GET_CONTROL: u32 = 93;
    pub const CTRL_GET_ZBC_CLEAR_TABLE: u32 = 94;
    pub const CTRL_SET_ZBC_COLOR_CLEAR: u32 = 95;
    pub const CTRL_SET_ZBC_DEPTH_CLEAR: u32 = 96;
    pub const CTRL_GPFIFO_SCHEDULE: u32 = 97;
    pub const CTRL_SET_TIMESLICE: u32 = 98;
    pub const CTRL_PREEMPT: u32 = 99;
    pub const CTRL_FIFO_DISABLE_CHANNELS: u32 = 100;
    pub const CTRL_SET_TSG_INTERLEAVE_LEVEL: u32 = 101;
    pub const CTRL_SET_CHANNEL_INTERLEAVE_LEVEL: u32 = 102;
    pub const GSP_RM_ALLOC: u32 = 103;
    pub const CTRL_GET_P2P_CAPS_V2: u32 = 104;
    pub const CTRL_CIPHER_AES_ENCRYPT: u32 = 105;
    pub const CTRL_CIPHER_SESSION_KEY: u32 = 106;
    pub const CTRL_CIPHER_SESSION_KEY_STATUS: u32 = 107;
    pub const CTRL_DBG_CLEAR_ALL_SM_ERROR_STATES: u32 = 108;
    pub const CTRL_DBG_READ_ALL_SM_ERROR_STATES: u32 = 109;
    pub const CTRL_DBG_SET_EXCEPTION_MASK: u32 = 110;
    pub const CTRL_GPU_PROMOTE_CTX: u32 = 111;
    pub const CTRL_GR_CTXSW_PREEMPTION_BIND: u32 = 112;
    pub const CTRL_GR_SET_CTXSW_PREEMPTION_MODE: u32 = 113;
    pub const CTRL_GR_CTXSW_ZCULL_BIND: u32 = 114;
    pub const CTRL_GPU_INITIALIZE_CTX: u32 = 115;
    pub const CTRL_VASPACE_COPY_SERVER_RESERVED_PDES: u32 = 116;
    pub const CTRL_FIFO_CLEAR_FAULTED_BIT: u32 = 117;
    pub const CTRL_GET_LATEST_ECC_ADDRESSES: u32 = 118;
    pub const CTRL_MC_SERVICE_INTERRUPTS: u32 = 119;
    pub const CTRL_DMA_SET_DEFAULT_VASPACE: u32 = 120;
    pub const CTRL_GET_CE_PCE_MASK: u32 = 121;
    pub const CTRL_GET_ZBC_CLEAR_TABLE_ENTRY: u32 = 122;
    pub const CTRL_GET_NVLINK_PEER_ID_MASK: u32 = 123;
    pub const CTRL_GET_NVLINK_STATUS: u32 = 124;
    pub const CTRL_GET_P2P_CAPS: u32 = 125;
    pub const CTRL_GET_P2P_CAPS_MATRIX: u32 = 126;
    pub const RESERVED_0: u32 = 127;
    pub const CTRL_RESERVE_PM_AREA_SMPC: u32 = 128;
    pub const CTRL_RESERVE_HWPM_LEGACY: u32 = 129;
    pub const CTRL_B0CC_EXEC_REG_OPS: u32 = 130;
    pub const CTRL_BIND_PM_RESOURCES: u32 = 131;
    pub const CTRL_DBG_SUSPEND_CONTEXT: u32 = 132;
    pub const CTRL_DBG_RESUME_CONTEXT: u32 = 133;
    pub const CTRL_DBG_EXEC_REG_OPS: u32 = 134;
    pub const CTRL_DBG_SET_MODE_MMU_DEBUG: u32 = 135;
    pub const CTRL_DBG_READ_SINGLE_SM_ERROR_STATE: u32 = 136;
    pub const CTRL_DBG_CLEAR_SINGLE_SM_ERROR_STATE: u32 = 137;
    pub const CTRL_DBG_SET_MODE_ERRBAR_DEBUG: u32 = 138;
    pub const CTRL_DBG_SET_NEXT_STOP_TRIGGER_TYPE: u32 = 139;
    pub const CTRL_ALLOC_PMA_STREAM: u32 = 140;
    pub const CTRL_PMA_STREAM_UPDATE_GET_PUT: u32 = 141;
    pub const CTRL_FB_GET_INFO_V2: u32 = 142;
    pub const CTRL_FIFO_SET_CHANNEL_PROPERTIES: u32 = 143;
    pub const CTRL_GR_GET_CTX_BUFFER_INFO: u32 = 144;
    pub const CTRL_KGR_GET_CTX_BUFFER_PTES: u32 = 145;
    pub const CTRL_GPU_EVICT_CTX: u32 = 146;
    pub const CTRL_FB_GET_FS_INFO: u32 = 147;
    pub const CTRL_GRMGR_GET_GR_FS_INFO: u32 = 148;
    pub const CTRL_STOP_CHANNEL: u32 = 149;
    pub const CTRL_GR_PC_SAMPLING_MODE: u32 = 150;
    pub const CTRL_PERF_RATED_TDP_GET_STATUS: u32 = 151;
    pub const CTRL_PERF_RATED_TDP_SET_CONTROL: u32 = 152;
    pub const CTRL_FREE_PMA_STREAM: u32 = 153;
    pub const CTRL_TIMER_SET_GR_TICK_FREQ: u32 = 154;
    pub const CTRL_FIFO_SETUP_VF_ZOMBIE_SUBCTX_PDB: u32 = 155;
    pub const GET_CONSOLIDATED_GR_STATIC_INFO: u32 = 156;
    pub const CTRL_DBG_SET_SINGLE_SM_SINGLE_STEP: u32 = 157;
    pub const CTRL_GR_GET_TPC_PARTITION_MODE: u32 = 158;
    pub const CTRL_GR_SET_TPC_PARTITION_MODE: u32 = 159;
    pub const UVM_PAGING_CHANNEL_ALLOCATE: u32 = 160;
    pub const UVM_PAGING_CHANNEL_DESTROY: u32 = 161;
    pub const UVM_PAGING_CHANNEL_MAP: u32 = 162;
    pub const UVM_PAGING_CHANNEL_UNMAP: u32 = 163;
    pub const UVM_PAGING_CHANNEL_PUSH_STREAM: u32 = 164;
    pub const UVM_PAGING_CHANNEL_SET_HANDLES: u32 = 165;
    pub const UVM_METHOD_STREAM_GUEST_PAGES_OPERATION: u32 = 166;
    pub const CTRL_INTERNAL_QUIESCE_PMA_CHANNEL: u32 = 167;
    pub const DCE_RM_INIT: u32 = 168;
    pub const REGISTER_VIRTUAL_EVENT_BUFFER: u32 = 169;
    pub const CTRL_EVENT_BUFFER_UPDATE_GET: u32 = 170;
    pub const GET_PLCABLE_ADDRESS_KIND: u32 = 171;
    pub const CTRL_PERF_LIMITS_SET_STATUS_V2: u32 = 172;
    pub const CTRL_INTERNAL_SRIOV_PROMOTE_PMA_STREAM: u32 = 173;
    pub const CTRL_GET_MMU_DEBUG_MODE: u32 = 174;
    pub const CTRL_INTERNAL_PROMOTE_FAULT_METHOD_BUFFERS: u32 = 175;
    pub const CTRL_FLCN_GET_CTX_BUFFER_SIZE: u32 = 176;
    pub const CTRL_FLCN_GET_CTX_BUFFER_INFO: u32 = 177;
    pub const DISABLE_CHANNELS: u32 = 178;
    pub const CTRL_FABRIC_MEMORY_DESCRIBE: u32 = 179;
    pub const CTRL_FABRIC_MEM_STATS: u32 = 180;
    pub const SAVE_HIBERNATION_DATA: u32 = 181;
    pub const RESTORE_HIBERNATION_DATA: u32 = 182;
    pub const CTRL_INTERNAL_MEMSYS_SET_ZBC_REFERENCED: u32 = 183;
    pub const CTRL_EXEC_PARTITIONS_CREATE: u32 = 184;
    pub const CTRL_EXEC_PARTITIONS_DELETE: u32 = 185;
    pub const CTRL_GPFIFO_GET_WORK_SUBMIT_TOKEN: u32 = 186;
    pub const CTRL_GPFIFO_SET_WORK_SUBMIT_TOKEN_NOTIF_INDEX: u32 = 187;
    pub const PMA_SCRUBBER_SHARED_BUFFER_GUEST_PAGES_OPERATION: u32 = 188;
    pub const CTRL_MASTER_GET_VIRTUAL_FUNCTION_ERROR_CONT_INTR_MASK: u32 = 189;
    pub const RESERVED_190: u32 = 190;
    pub const CTRL_SUBDEVICE_GET_P2P_CAPS: u32 = 191;
    pub const CTRL_BUS_SET_P2P_MAPPING: u32 = 192;
    pub const CTRL_BUS_UNSET_P2P_MAPPING: u32 = 193;
    pub const CTRL_FLA_SETUP_INSTANCE_MEM_BLOCK: u32 = 194;
    pub const CTRL_GPU_MIGRATABLE_OPS: u32 = 195;
    pub const CTRL_GET_TOTAL_HS_CREDITS: u32 = 196;
    pub const CTRL_GET_HS_CREDITS: u32 = 197;
    pub const CTRL_SET_HS_CREDITS: u32 = 198;
    pub const CTRL_PM_AREA_PC_SAMPLER: u32 = 199;
    pub const INVALIDATE_TLB: u32 = 200;
    pub const CTRL_GPU_QUERY_ECC_STATUS: u32 = 201;
    pub const ECC_NOTIFIER_WRITE_ACK: u32 = 202;
    pub const CTRL_DBG_GET_MODE_MMU_DEBUG: u32 = 203;
    pub const RM_API_CONTROL: u32 = 204;
    pub const CTRL_CMD_INTERNAL_GPU_START_FABRIC_PROBE: u32 = 205;
    pub const CTRL_NVLINK_GET_INBAND_RECEIVED_DATA: u32 = 206;
    pub const GET_STATIC_DATA: u32 = 207;
    pub const RESERVED_208: u32 = 208;
    pub const CTRL_GPU_GET_INFO_V2: u32 = 209;
    pub const GET_BRAND_CAPS: u32 = 210;
    pub const CTRL_CMD_NVLINK_INBAND_SEND_DATA: u32 = 211;
    pub const UPDATE_GPM_GUEST_BUFFER_INFO: u32 = 212;
    pub const CTRL_CMD_INTERNAL_CONTROL_GSP_TRACE: u32 = 213;
    pub const CTRL_SET_ZBC_STENCIL_CLEAR: u32 = 214;
    pub const CTRL_SUBDEVICE_GET_VGPU_HEAP_STATS: u32 = 215;
    pub const CTRL_SUBDEVICE_GET_LIBOS_HEAP_STATS: u32 = 216;
    pub const CTRL_DBG_SET_MODE_MMU_GCC_DEBUG: u32 = 217;
    pub const CTRL_DBG_GET_MODE_MMU_GCC_DEBUG: u32 = 218;
    pub const CTRL_RESERVE_HES: u32 = 219;
    pub const CTRL_RELEASE_HES: u32 = 220;
    pub const CTRL_RESERVE_CCU_PROF: u32 = 221;
    pub const CTRL_RELEASE_CCU_PROF: u32 = 222;
    pub const SETUP_HIBERNATION_BUFFER: u32 = 223;
    pub const CTRL_CMD_GET_CHIPLET_HS_CREDIT_POOL: u32 = 224;
    pub const CTRL_CMD_GET_HS_CREDITS_MAPPING: u32 = 225;
    pub const CTRL_EXEC_PARTITIONS_EXPORT: u32 = 226;
    pub const CTRL_CMD_INTERNAL_GPU_CHECK_CTS_ID_VALID: u32 = 227;
    pub const INIT_GSP_TRACE_CRASH_BUFFER: u32 = 228;
    pub const CTRL_GPU_SET_MIGRATION_BLOCK: u32 = 229;
    pub const CTRL_FIFO_VGPU_SWRUNLIST_SUBMIT: u32 = 230;
    pub const CTRL_FIFO_VGPU_SWRUNLIST_CHANNEL_UPDATE: u32 = 231;
    pub const SEND_GUEST_STUN_COMPLETION: u32 = 232;
    pub const NUM_FUNCTIONS: u32 = 233;
}

/// All `NV_VGPU_MSG_EVENT_*` GSP-RM async event IDs (R580 `0x1000..=0x1022` + R6xx `0x1023..=0x102e`). 580.178.04
/// numbers `NVLINK_ABM_FABRIC_HEALTH_MASK_UPDATE` 0x1023; 615.71.09 and later give 0x1023 to `TRIGGER_BUGCHECK` and move
/// the NVLink event to 0x102d, which is the numbering kept here (`gpu::gsp_event` has each release's).
pub mod event {
    pub const FIRST_EVENT: u32 = 0x1000;
    pub const GSP_INIT_DONE: u32 = 0x1001;
    pub const GSP_RUN_CPU_SEQUENCER: u32 = 0x1002;
    pub const POST_EVENT: u32 = 0x1003;
    pub const RC_TRIGGERED: u32 = 0x1004;
    pub const MMU_FAULT_QUEUED: u32 = 0x1005;
    pub const OS_ERROR_LOG: u32 = 0x1006;
    pub const RG_LINE_INTR: u32 = 0x1007;
    pub const GPUACCT_PERFMON_UTIL_SAMPLES: u32 = 0x1008;
    pub const SIM_READ: u32 = 0x1009;
    pub const SIM_WRITE: u32 = 0x100a;
    pub const SEMAPHORE_SCHEDULE_CALLBACK: u32 = 0x100b;
    pub const UCODE_LIBOS_PRINT: u32 = 0x100c;
    pub const VGPU_GSP_PLUGIN_TRIGGERED: u32 = 0x100d;
    pub const PERF_GPU_BOOST_SYNC_LIMITS_CALLBACK: u32 = 0x100e;
    pub const PERF_BRIDGELESS_INFO_UPDATE: u32 = 0x100f;
    pub const VGPU_CONFIG: u32 = 0x1010;
    pub const DISPLAY_MODESET: u32 = 0x1011;
    pub const EXTDEV_INTR_SERVICE: u32 = 0x1012;
    pub const NVLINK_INBAND_RECEIVED_DATA_256: u32 = 0x1013;
    pub const NVLINK_INBAND_RECEIVED_DATA_512: u32 = 0x1014;
    pub const NVLINK_INBAND_RECEIVED_DATA_1024: u32 = 0x1015;
    pub const NVLINK_INBAND_RECEIVED_DATA_2048: u32 = 0x1016;
    pub const NVLINK_INBAND_RECEIVED_DATA_4096: u32 = 0x1017;
    pub const TIMED_SEMAPHORE_RELEASE: u32 = 0x1018;
    pub const NVLINK_IS_GPU_DEGRADED: u32 = 0x1019;
    pub const PFM_REQ_HNDLR_STATE_SYNC_CALLBACK: u32 = 0x101a;
    pub const NVLINK_FAULT_UP: u32 = 0x101b;
    pub const GSP_LOCKDOWN_NOTICE: u32 = 0x101c;
    pub const MIG_CI_CONFIG_UPDATE: u32 = 0x101d;
    pub const UPDATE_GSP_TRACE: u32 = 0x101e;
    pub const NVLINK_FATAL_ERROR_RECOVERY: u32 = 0x101f;
    pub const GSP_POST_NOCAT_RECORD: u32 = 0x1020;
    pub const FECS_ERROR: u32 = 0x1021;
    pub const RECOVERY_ACTION: u32 = 0x1022;
    pub const TRIGGER_BUGCHECK: u32 = 0x1023;
    pub const BIND_BAR2: u32 = 0x1024;
    pub const FORCED_DRIVER_SHUTDOWN: u32 = 0x1025;
    pub const GSP_LOAD_EXEC_GENERIC_BOOTLOADER: u32 = 0x1026;
    pub const GSP_LOAD_EXEC_HS_BINARY: u32 = 0x1027;
    pub const UPDATE_GRID_DISPLAYLESS_PARAMS: u32 = 0x1028;
    pub const PMU_HALTED: u32 = 0x1029;
    pub const ECC_POSSIBLE_ERR_FAST_PATH: u32 = 0x102a;
    pub const NVLINK_TRAFFIC_QUIESCE_NOTIFY: u32 = 0x102b;
    pub const GPU_GFM_STATE_CHANGE: u32 = 0x102c;
    pub const NVLINK_ABM_FABRIC_HEALTH_MASK_UPDATE: u32 = 0x102d;
    pub const NUM_EVENTS: u32 = 0x102e;
}

/// Owning OpenRM unit tag from `X(UNIT, RPC, VAL)`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RpcUnit {
    Rm,
    Vgpu,
    Gsp,
    Other,
}

/// Static descriptor for one `NV_VGPU_MSG_FUNCTION_*` RPC opcode.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RpcDescriptor {
    pub id: u32,
    pub name: &'static str,
    pub unit: RpcUnit,
    pub deprecated: bool,
    pub r620_addition: bool,
}

/// Static descriptor for one `NV_VGPU_MSG_EVENT_*` async event opcode.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EventDescriptor {
    pub id: u32,
    pub name: &'static str,
    pub sentinel: bool,
    pub r620_addition: bool,
}

/// Decoded 32-byte `rpc_message_header_v`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RpcWireHeader {
    pub header_version: u32,
    pub signature: u32,
    pub length: u32,
    pub function: u32,
    pub rpc_result: u32,
    pub rpc_result_private: u32,
    pub sequence: u32,
    pub spare: u32,
}

/// Wire-codec validation errors.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CodecError {
    BufferTooSmall,
    BadVersion,
    BadSignature,
    BadLength,
    UnknownFunction,
    UnknownEvent,
    SentinelId,
    TruncatedPayload,
}

/// Decoded GSP-RM async event payload classification.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DecodedAsyncEvent<'a> {
    /// `event::GSP_INIT_DONE`
    GspInitDone { payload: &'a [u8] },
    /// `event::GSP_RUN_CPU_SEQUENCER`
    RunCpuSequencer { payload: &'a [u8] },
    /// `event::POST_EVENT` (client, object, notify_index, info32)
    PostEvent {
        client: u32,
        object: u32,
        notify_index: u32,
        info32: u32,
        payload: &'a [u8],
    },
    /// `event::RC_TRIGGERED` (`rpc_rc_triggered_v17_02`: engine_type@0, chid@4, except_type@16)
    RcTriggered {
        engine_type: u32,
        chid: u32,
        except_type: u32,
        payload: &'a [u8],
    },
    /// `event::MMU_FAULT_QUEUED`
    MmuFaultQueued { payload: &'a [u8] },
    /// `event::OS_ERROR_LOG` (`rpc_os_error_log_v17_00`: except_type@0, runlist_id@8, chid@12)
    OsErrorLog {
        except_type: u32,
        runlist_id: u32,
        chid: u32,
        payload: &'a [u8],
    },
    /// `event::UCODE_LIBOS_PRINT`
    UcodeLibosPrint { payload: &'a [u8] },
    /// `event::DISPLAY_MODESET`
    DisplayModeset { payload: &'a [u8] },
    /// `event::PMU_HALTED`
    PmuHalted { payload: &'a [u8] },
    /// `event::ECC_POSSIBLE_ERR_FAST_PATH`
    EccPossibleErrFastPath { payload: &'a [u8] },
    /// All other registered `NV_VGPU_MSG_EVENT_*` async events.
    Registered {
        desc: &'static EventDescriptor,
        payload: &'a [u8],
    },
}

pub const RPC_DESCRIPTORS: &[RpcDescriptor] = &[
    RpcDescriptor {
        id: function::NOP,
        name: "NOP",
        unit: RpcUnit::Rm,
        deprecated: false,
        r620_addition: false,
    },
    RpcDescriptor {
        id: function::SET_GUEST_SYSTEM_INFO,
        name: "SET_GUEST_SYSTEM_INFO",
        unit: RpcUnit::Rm,
        deprecated: false,
        r620_addition: false,
    },
    RpcDescriptor {
        id: function::ALLOC_ROOT,
        name: "ALLOC_ROOT",
        unit: RpcUnit::Rm,
        deprecated: false,
        r620_addition: false,
    },
    RpcDescriptor {
        id: function::ALLOC_DEVICE,
        name: "ALLOC_DEVICE",
        unit: RpcUnit::Rm,
        deprecated: true,
        r620_addition: false,
    },
    RpcDescriptor {
        id: function::ALLOC_MEMORY,
        name: "ALLOC_MEMORY",
        unit: RpcUnit::Rm,
        deprecated: false,
        r620_addition: false,
    },
    RpcDescriptor {
        id: function::ALLOC_CTX_DMA,
        name: "ALLOC_CTX_DMA",
        unit: RpcUnit::Rm,
        deprecated: false,
        r620_addition: false,
    },
    RpcDescriptor {
        id: function::ALLOC_CHANNEL_DMA,
        name: "ALLOC_CHANNEL_DMA",
        unit: RpcUnit::Rm,
        deprecated: false,
        r620_addition: false,
    },
    RpcDescriptor {
        id: function::MAP_MEMORY,
        name: "MAP_MEMORY",
        unit: RpcUnit::Rm,
        deprecated: false,
        r620_addition: false,
    },
    RpcDescriptor {
        id: function::BIND_CTX_DMA,
        name: "BIND_CTX_DMA",
        unit: RpcUnit::Rm,
        deprecated: true,
        r620_addition: false,
    },
    RpcDescriptor {
        id: function::ALLOC_OBJECT,
        name: "ALLOC_OBJECT",
        unit: RpcUnit::Rm,
        deprecated: false,
        r620_addition: false,
    },
    RpcDescriptor {
        id: function::FREE,
        name: "FREE",
        unit: RpcUnit::Rm,
        deprecated: false,
        r620_addition: false,
    },
    RpcDescriptor {
        id: function::LOG,
        name: "LOG",
        unit: RpcUnit::Rm,
        deprecated: false,
        r620_addition: false,
    },
    RpcDescriptor {
        id: function::ALLOC_VIDMEM,
        name: "ALLOC_VIDMEM",
        unit: RpcUnit::Rm,
        deprecated: false,
        r620_addition: false,
    },
    RpcDescriptor {
        id: function::UNMAP_MEMORY,
        name: "UNMAP_MEMORY",
        unit: RpcUnit::Rm,
        deprecated: false,
        r620_addition: false,
    },
    RpcDescriptor {
        id: function::MAP_MEMORY_DMA,
        name: "MAP_MEMORY_DMA",
        unit: RpcUnit::Rm,
        deprecated: false,
        r620_addition: false,
    },
    RpcDescriptor {
        id: function::UNMAP_MEMORY_DMA,
        name: "UNMAP_MEMORY_DMA",
        unit: RpcUnit::Rm,
        deprecated: false,
        r620_addition: false,
    },
    RpcDescriptor {
        id: function::GET_EDID,
        name: "GET_EDID",
        unit: RpcUnit::Rm,
        deprecated: true,
        r620_addition: false,
    },
    RpcDescriptor {
        id: function::ALLOC_DISP_CHANNEL,
        name: "ALLOC_DISP_CHANNEL",
        unit: RpcUnit::Rm,
        deprecated: false,
        r620_addition: false,
    },
    RpcDescriptor {
        id: function::ALLOC_DISP_OBJECT,
        name: "ALLOC_DISP_OBJECT",
        unit: RpcUnit::Rm,
        deprecated: false,
        r620_addition: false,
    },
    RpcDescriptor {
        id: function::ALLOC_SUBDEVICE,
        name: "ALLOC_SUBDEVICE",
        unit: RpcUnit::Rm,
        deprecated: false,
        r620_addition: false,
    },
    RpcDescriptor {
        id: function::ALLOC_DYNAMIC_MEMORY,
        name: "ALLOC_DYNAMIC_MEMORY",
        unit: RpcUnit::Rm,
        deprecated: false,
        r620_addition: false,
    },
    RpcDescriptor {
        id: function::DUP_OBJECT,
        name: "DUP_OBJECT",
        unit: RpcUnit::Rm,
        deprecated: false,
        r620_addition: false,
    },
    RpcDescriptor {
        id: function::IDLE_CHANNELS,
        name: "IDLE_CHANNELS",
        unit: RpcUnit::Rm,
        deprecated: false,
        r620_addition: false,
    },
    RpcDescriptor {
        id: function::ALLOC_EVENT,
        name: "ALLOC_EVENT",
        unit: RpcUnit::Rm,
        deprecated: false,
        r620_addition: false,
    },
    RpcDescriptor {
        id: function::SEND_EVENT,
        name: "SEND_EVENT",
        unit: RpcUnit::Rm,
        deprecated: true,
        r620_addition: false,
    },
    RpcDescriptor {
        id: function::REMAPPER_CONTROL,
        name: "REMAPPER_CONTROL",
        unit: RpcUnit::Rm,
        deprecated: true,
        r620_addition: false,
    },
    RpcDescriptor {
        id: function::DMA_CONTROL,
        name: "DMA_CONTROL",
        unit: RpcUnit::Rm,
        deprecated: true,
        r620_addition: false,
    },
    RpcDescriptor {
        id: function::DMA_FILL_PTE_MEM,
        name: "DMA_FILL_PTE_MEM",
        unit: RpcUnit::Rm,
        deprecated: false,
        r620_addition: false,
    },
    RpcDescriptor {
        id: function::MANAGE_HW_RESOURCE,
        name: "MANAGE_HW_RESOURCE",
        unit: RpcUnit::Rm,
        deprecated: false,
        r620_addition: false,
    },
    RpcDescriptor {
        id: function::BIND_ARBITRARY_CTX_DMA,
        name: "BIND_ARBITRARY_CTX_DMA",
        unit: RpcUnit::Rm,
        deprecated: true,
        r620_addition: false,
    },
    RpcDescriptor {
        id: function::CREATE_FB_SEGMENT,
        name: "CREATE_FB_SEGMENT",
        unit: RpcUnit::Rm,
        deprecated: false,
        r620_addition: false,
    },
    RpcDescriptor {
        id: function::DESTROY_FB_SEGMENT,
        name: "DESTROY_FB_SEGMENT",
        unit: RpcUnit::Rm,
        deprecated: false,
        r620_addition: false,
    },
    RpcDescriptor {
        id: function::ALLOC_SHARE_DEVICE,
        name: "ALLOC_SHARE_DEVICE",
        unit: RpcUnit::Rm,
        deprecated: false,
        r620_addition: false,
    },
    RpcDescriptor {
        id: function::DEFERRED_API_CONTROL,
        name: "DEFERRED_API_CONTROL",
        unit: RpcUnit::Rm,
        deprecated: false,
        r620_addition: false,
    },
    RpcDescriptor {
        id: function::REMOVE_DEFERRED_API,
        name: "REMOVE_DEFERRED_API",
        unit: RpcUnit::Rm,
        deprecated: false,
        r620_addition: false,
    },
    RpcDescriptor {
        id: function::SIM_ESCAPE_READ,
        name: "SIM_ESCAPE_READ",
        unit: RpcUnit::Rm,
        deprecated: false,
        r620_addition: false,
    },
    RpcDescriptor {
        id: function::SIM_ESCAPE_WRITE,
        name: "SIM_ESCAPE_WRITE",
        unit: RpcUnit::Rm,
        deprecated: false,
        r620_addition: false,
    },
    RpcDescriptor {
        id: function::SIM_MANAGE_DISPLAY_CONTEXT_DMA,
        name: "SIM_MANAGE_DISPLAY_CONTEXT_DMA",
        unit: RpcUnit::Rm,
        deprecated: false,
        r620_addition: false,
    },
    RpcDescriptor {
        id: function::FREE_VIDMEM_VIRT,
        name: "FREE_VIDMEM_VIRT",
        unit: RpcUnit::Rm,
        deprecated: false,
        r620_addition: false,
    },
    RpcDescriptor {
        id: function::PERF_GET_PSTATE_INFO,
        name: "PERF_GET_PSTATE_INFO",
        unit: RpcUnit::Rm,
        deprecated: true,
        r620_addition: false,
    },
    RpcDescriptor {
        id: function::PERF_GET_PERFMON_SAMPLE,
        name: "PERF_GET_PERFMON_SAMPLE",
        unit: RpcUnit::Rm,
        deprecated: false,
        r620_addition: false,
    },
    RpcDescriptor {
        id: function::PERF_GET_VIRTUAL_PSTATE_INFO,
        name: "PERF_GET_VIRTUAL_PSTATE_INFO",
        unit: RpcUnit::Rm,
        deprecated: true,
        r620_addition: false,
    },
    RpcDescriptor {
        id: function::PERF_GET_LEVEL_INFO,
        name: "PERF_GET_LEVEL_INFO",
        unit: RpcUnit::Rm,
        deprecated: false,
        r620_addition: false,
    },
    RpcDescriptor {
        id: function::MAP_SEMA_MEMORY,
        name: "MAP_SEMA_MEMORY",
        unit: RpcUnit::Rm,
        deprecated: false,
        r620_addition: false,
    },
    RpcDescriptor {
        id: function::UNMAP_SEMA_MEMORY,
        name: "UNMAP_SEMA_MEMORY",
        unit: RpcUnit::Rm,
        deprecated: false,
        r620_addition: false,
    },
    RpcDescriptor {
        id: function::SET_SURFACE_PROPERTIES,
        name: "SET_SURFACE_PROPERTIES",
        unit: RpcUnit::Rm,
        deprecated: false,
        r620_addition: false,
    },
    RpcDescriptor {
        id: function::CLEANUP_SURFACE,
        name: "CLEANUP_SURFACE",
        unit: RpcUnit::Rm,
        deprecated: false,
        r620_addition: false,
    },
    RpcDescriptor {
        id: function::UNLOADING_GUEST_DRIVER,
        name: "UNLOADING_GUEST_DRIVER",
        unit: RpcUnit::Rm,
        deprecated: false,
        r620_addition: false,
    },
    RpcDescriptor {
        id: function::TDR_SET_TIMEOUT_STATE,
        name: "TDR_SET_TIMEOUT_STATE",
        unit: RpcUnit::Rm,
        deprecated: false,
        r620_addition: false,
    },
    RpcDescriptor {
        id: function::SWITCH_TO_VGA,
        name: "SWITCH_TO_VGA",
        unit: RpcUnit::Rm,
        deprecated: false,
        r620_addition: false,
    },
    RpcDescriptor {
        id: function::GPU_EXEC_REG_OPS,
        name: "GPU_EXEC_REG_OPS",
        unit: RpcUnit::Rm,
        deprecated: false,
        r620_addition: false,
    },
    RpcDescriptor {
        id: function::GET_STATIC_INFO,
        name: "GET_STATIC_INFO",
        unit: RpcUnit::Rm,
        deprecated: false,
        r620_addition: false,
    },
    RpcDescriptor {
        id: function::ALLOC_VIRTMEM,
        name: "ALLOC_VIRTMEM",
        unit: RpcUnit::Rm,
        deprecated: false,
        r620_addition: false,
    },
    RpcDescriptor {
        id: function::UPDATE_PDE_2,
        name: "UPDATE_PDE_2",
        unit: RpcUnit::Rm,
        deprecated: false,
        r620_addition: false,
    },
    RpcDescriptor {
        id: function::SET_PAGE_DIRECTORY,
        name: "SET_PAGE_DIRECTORY",
        unit: RpcUnit::Rm,
        deprecated: false,
        r620_addition: false,
    },
    RpcDescriptor {
        id: function::GET_STATIC_PSTATE_INFO,
        name: "GET_STATIC_PSTATE_INFO",
        unit: RpcUnit::Rm,
        deprecated: false,
        r620_addition: false,
    },
    RpcDescriptor {
        id: function::TRANSLATE_GUEST_GPU_PTES,
        name: "TRANSLATE_GUEST_GPU_PTES",
        unit: RpcUnit::Rm,
        deprecated: false,
        r620_addition: false,
    },
    RpcDescriptor {
        id: function::RESERVED_57,
        name: "RESERVED_57",
        unit: RpcUnit::Rm,
        deprecated: false,
        r620_addition: false,
    },
    RpcDescriptor {
        id: function::RESET_CURRENT_GR_CONTEXT,
        name: "RESET_CURRENT_GR_CONTEXT",
        unit: RpcUnit::Rm,
        deprecated: true,
        r620_addition: false,
    },
    RpcDescriptor {
        id: function::SET_SEMA_MEM_VALIDATION_STATE,
        name: "SET_SEMA_MEM_VALIDATION_STATE",
        unit: RpcUnit::Rm,
        deprecated: false,
        r620_addition: false,
    },
    RpcDescriptor {
        id: function::GET_ENGINE_UTILIZATION,
        name: "GET_ENGINE_UTILIZATION",
        unit: RpcUnit::Rm,
        deprecated: false,
        r620_addition: false,
    },
    RpcDescriptor {
        id: function::UPDATE_GPU_PDES,
        name: "UPDATE_GPU_PDES",
        unit: RpcUnit::Rm,
        deprecated: false,
        r620_addition: false,
    },
    RpcDescriptor {
        id: function::GET_ENCODER_CAPACITY,
        name: "GET_ENCODER_CAPACITY",
        unit: RpcUnit::Rm,
        deprecated: false,
        r620_addition: false,
    },
    RpcDescriptor {
        id: function::VGPU_PF_REG_READ32,
        name: "VGPU_PF_REG_READ32",
        unit: RpcUnit::Rm,
        deprecated: true,
        r620_addition: false,
    },
    RpcDescriptor {
        id: function::SET_GUEST_SYSTEM_INFO_EXT,
        name: "SET_GUEST_SYSTEM_INFO_EXT",
        unit: RpcUnit::Rm,
        deprecated: false,
        r620_addition: false,
    },
    RpcDescriptor {
        id: function::GET_GSP_STATIC_INFO,
        name: "GET_GSP_STATIC_INFO",
        unit: RpcUnit::Gsp,
        deprecated: false,
        r620_addition: false,
    },
    RpcDescriptor {
        id: function::RMFS_INIT,
        name: "RMFS_INIT",
        unit: RpcUnit::Rm,
        deprecated: true,
        r620_addition: false,
    },
    RpcDescriptor {
        id: function::RMFS_CLOSE_QUEUE,
        name: "RMFS_CLOSE_QUEUE",
        unit: RpcUnit::Rm,
        deprecated: true,
        r620_addition: false,
    },
    RpcDescriptor {
        id: function::RMFS_CLEANUP,
        name: "RMFS_CLEANUP",
        unit: RpcUnit::Rm,
        deprecated: true,
        r620_addition: false,
    },
    RpcDescriptor {
        id: function::RMFS_TEST,
        name: "RMFS_TEST",
        unit: RpcUnit::Rm,
        deprecated: true,
        r620_addition: false,
    },
    RpcDescriptor {
        id: function::UPDATE_BAR_PDE,
        name: "UPDATE_BAR_PDE",
        unit: RpcUnit::Rm,
        deprecated: false,
        r620_addition: false,
    },
    RpcDescriptor {
        id: function::CONTINUATION_RECORD,
        name: "CONTINUATION_RECORD",
        unit: RpcUnit::Rm,
        deprecated: false,
        r620_addition: false,
    },
    RpcDescriptor {
        id: function::GSP_SET_SYSTEM_INFO,
        name: "GSP_SET_SYSTEM_INFO",
        unit: RpcUnit::Rm,
        deprecated: true,
        r620_addition: false,
    },
    RpcDescriptor {
        id: function::SET_REGISTRY,
        name: "SET_REGISTRY",
        unit: RpcUnit::Rm,
        deprecated: true,
        r620_addition: false,
    },
    RpcDescriptor {
        id: function::GSP_INIT_POST_OBJGPU,
        name: "GSP_INIT_POST_OBJGPU",
        unit: RpcUnit::Gsp,
        deprecated: true,
        r620_addition: false,
    },
    RpcDescriptor {
        id: function::SUBDEV_EVENT_SET_NOTIFICATION,
        name: "SUBDEV_EVENT_SET_NOTIFICATION",
        unit: RpcUnit::Rm,
        deprecated: true,
        r620_addition: false,
    },
    RpcDescriptor {
        id: function::GSP_RM_CONTROL,
        name: "GSP_RM_CONTROL",
        unit: RpcUnit::Gsp,
        deprecated: false,
        r620_addition: false,
    },
    RpcDescriptor {
        id: function::GET_STATIC_INFO2,
        name: "GET_STATIC_INFO2",
        unit: RpcUnit::Rm,
        deprecated: false,
        r620_addition: false,
    },
    RpcDescriptor {
        id: function::DUMP_PROTOBUF_COMPONENT,
        name: "DUMP_PROTOBUF_COMPONENT",
        unit: RpcUnit::Rm,
        deprecated: false,
        r620_addition: false,
    },
    RpcDescriptor {
        id: function::UNSET_PAGE_DIRECTORY,
        name: "UNSET_PAGE_DIRECTORY",
        unit: RpcUnit::Rm,
        deprecated: false,
        r620_addition: false,
    },
    RpcDescriptor {
        id: function::GET_CONSOLIDATED_STATIC_INFO,
        name: "GET_CONSOLIDATED_STATIC_INFO",
        unit: RpcUnit::Rm,
        deprecated: true,
        r620_addition: false,
    },
    RpcDescriptor {
        id: function::GMMU_REGISTER_FAULT_BUFFER,
        name: "GMMU_REGISTER_FAULT_BUFFER",
        unit: RpcUnit::Rm,
        deprecated: true,
        r620_addition: false,
    },
    RpcDescriptor {
        id: function::GMMU_UNREGISTER_FAULT_BUFFER,
        name: "GMMU_UNREGISTER_FAULT_BUFFER",
        unit: RpcUnit::Rm,
        deprecated: true,
        r620_addition: false,
    },
    RpcDescriptor {
        id: function::GMMU_REGISTER_CLIENT_SHADOW_FAULT_BUFFER,
        name: "GMMU_REGISTER_CLIENT_SHADOW_FAULT_BUFFER",
        unit: RpcUnit::Rm,
        deprecated: true,
        r620_addition: false,
    },
    RpcDescriptor {
        id: function::GMMU_UNREGISTER_CLIENT_SHADOW_FAULT_BUFFER,
        name: "GMMU_UNREGISTER_CLIENT_SHADOW_FAULT_BUFFER",
        unit: RpcUnit::Rm,
        deprecated: true,
        r620_addition: false,
    },
    RpcDescriptor {
        id: function::CTRL_SET_VGPU_FB_USAGE,
        name: "CTRL_SET_VGPU_FB_USAGE",
        unit: RpcUnit::Rm,
        deprecated: false,
        r620_addition: false,
    },
    RpcDescriptor {
        id: function::CTRL_NVFBC_SW_SESSION_UPDATE_INFO,
        name: "CTRL_NVFBC_SW_SESSION_UPDATE_INFO",
        unit: RpcUnit::Rm,
        deprecated: false,
        r620_addition: false,
    },
    RpcDescriptor {
        id: function::CTRL_NVENC_SW_SESSION_UPDATE_INFO,
        name: "CTRL_NVENC_SW_SESSION_UPDATE_INFO",
        unit: RpcUnit::Rm,
        deprecated: false,
        r620_addition: false,
    },
    RpcDescriptor {
        id: function::CTRL_RESET_CHANNEL,
        name: "CTRL_RESET_CHANNEL",
        unit: RpcUnit::Rm,
        deprecated: false,
        r620_addition: false,
    },
    RpcDescriptor {
        id: function::CTRL_RESET_ISOLATED_CHANNEL,
        name: "CTRL_RESET_ISOLATED_CHANNEL",
        unit: RpcUnit::Rm,
        deprecated: false,
        r620_addition: false,
    },
    RpcDescriptor {
        id: function::CTRL_GPU_HANDLE_VF_PRI_FAULT,
        name: "CTRL_GPU_HANDLE_VF_PRI_FAULT",
        unit: RpcUnit::Rm,
        deprecated: false,
        r620_addition: false,
    },
    RpcDescriptor {
        id: function::CTRL_CLK_GET_EXTENDED_INFO,
        name: "CTRL_CLK_GET_EXTENDED_INFO",
        unit: RpcUnit::Rm,
        deprecated: false,
        r620_addition: false,
    },
    RpcDescriptor {
        id: function::CTRL_PERF_BOOST,
        name: "CTRL_PERF_BOOST",
        unit: RpcUnit::Rm,
        deprecated: false,
        r620_addition: false,
    },
    RpcDescriptor {
        id: function::CTRL_PERF_VPSTATES_GET_CONTROL,
        name: "CTRL_PERF_VPSTATES_GET_CONTROL",
        unit: RpcUnit::Rm,
        deprecated: false,
        r620_addition: false,
    },
    RpcDescriptor {
        id: function::CTRL_GET_ZBC_CLEAR_TABLE,
        name: "CTRL_GET_ZBC_CLEAR_TABLE",
        unit: RpcUnit::Rm,
        deprecated: false,
        r620_addition: false,
    },
    RpcDescriptor {
        id: function::CTRL_SET_ZBC_COLOR_CLEAR,
        name: "CTRL_SET_ZBC_COLOR_CLEAR",
        unit: RpcUnit::Rm,
        deprecated: false,
        r620_addition: false,
    },
    RpcDescriptor {
        id: function::CTRL_SET_ZBC_DEPTH_CLEAR,
        name: "CTRL_SET_ZBC_DEPTH_CLEAR",
        unit: RpcUnit::Rm,
        deprecated: false,
        r620_addition: false,
    },
    RpcDescriptor {
        id: function::CTRL_GPFIFO_SCHEDULE,
        name: "CTRL_GPFIFO_SCHEDULE",
        unit: RpcUnit::Rm,
        deprecated: false,
        r620_addition: false,
    },
    RpcDescriptor {
        id: function::CTRL_SET_TIMESLICE,
        name: "CTRL_SET_TIMESLICE",
        unit: RpcUnit::Rm,
        deprecated: false,
        r620_addition: false,
    },
    RpcDescriptor {
        id: function::CTRL_PREEMPT,
        name: "CTRL_PREEMPT",
        unit: RpcUnit::Rm,
        deprecated: false,
        r620_addition: false,
    },
    RpcDescriptor {
        id: function::CTRL_FIFO_DISABLE_CHANNELS,
        name: "CTRL_FIFO_DISABLE_CHANNELS",
        unit: RpcUnit::Rm,
        deprecated: false,
        r620_addition: false,
    },
    RpcDescriptor {
        id: function::CTRL_SET_TSG_INTERLEAVE_LEVEL,
        name: "CTRL_SET_TSG_INTERLEAVE_LEVEL",
        unit: RpcUnit::Rm,
        deprecated: false,
        r620_addition: false,
    },
    RpcDescriptor {
        id: function::CTRL_SET_CHANNEL_INTERLEAVE_LEVEL,
        name: "CTRL_SET_CHANNEL_INTERLEAVE_LEVEL",
        unit: RpcUnit::Rm,
        deprecated: false,
        r620_addition: false,
    },
    RpcDescriptor {
        id: function::GSP_RM_ALLOC,
        name: "GSP_RM_ALLOC",
        unit: RpcUnit::Gsp,
        deprecated: false,
        r620_addition: false,
    },
    RpcDescriptor {
        id: function::CTRL_GET_P2P_CAPS_V2,
        name: "CTRL_GET_P2P_CAPS_V2",
        unit: RpcUnit::Rm,
        deprecated: false,
        r620_addition: false,
    },
    RpcDescriptor {
        id: function::CTRL_CIPHER_AES_ENCRYPT,
        name: "CTRL_CIPHER_AES_ENCRYPT",
        unit: RpcUnit::Rm,
        deprecated: false,
        r620_addition: false,
    },
    RpcDescriptor {
        id: function::CTRL_CIPHER_SESSION_KEY,
        name: "CTRL_CIPHER_SESSION_KEY",
        unit: RpcUnit::Rm,
        deprecated: false,
        r620_addition: false,
    },
    RpcDescriptor {
        id: function::CTRL_CIPHER_SESSION_KEY_STATUS,
        name: "CTRL_CIPHER_SESSION_KEY_STATUS",
        unit: RpcUnit::Rm,
        deprecated: false,
        r620_addition: false,
    },
    RpcDescriptor {
        id: function::CTRL_DBG_CLEAR_ALL_SM_ERROR_STATES,
        name: "CTRL_DBG_CLEAR_ALL_SM_ERROR_STATES",
        unit: RpcUnit::Rm,
        deprecated: false,
        r620_addition: false,
    },
    RpcDescriptor {
        id: function::CTRL_DBG_READ_ALL_SM_ERROR_STATES,
        name: "CTRL_DBG_READ_ALL_SM_ERROR_STATES",
        unit: RpcUnit::Rm,
        deprecated: false,
        r620_addition: false,
    },
    RpcDescriptor {
        id: function::CTRL_DBG_SET_EXCEPTION_MASK,
        name: "CTRL_DBG_SET_EXCEPTION_MASK",
        unit: RpcUnit::Rm,
        deprecated: false,
        r620_addition: false,
    },
    RpcDescriptor {
        id: function::CTRL_GPU_PROMOTE_CTX,
        name: "CTRL_GPU_PROMOTE_CTX",
        unit: RpcUnit::Rm,
        deprecated: false,
        r620_addition: false,
    },
    RpcDescriptor {
        id: function::CTRL_GR_CTXSW_PREEMPTION_BIND,
        name: "CTRL_GR_CTXSW_PREEMPTION_BIND",
        unit: RpcUnit::Rm,
        deprecated: false,
        r620_addition: false,
    },
    RpcDescriptor {
        id: function::CTRL_GR_SET_CTXSW_PREEMPTION_MODE,
        name: "CTRL_GR_SET_CTXSW_PREEMPTION_MODE",
        unit: RpcUnit::Rm,
        deprecated: false,
        r620_addition: false,
    },
    RpcDescriptor {
        id: function::CTRL_GR_CTXSW_ZCULL_BIND,
        name: "CTRL_GR_CTXSW_ZCULL_BIND",
        unit: RpcUnit::Rm,
        deprecated: false,
        r620_addition: false,
    },
    RpcDescriptor {
        id: function::CTRL_GPU_INITIALIZE_CTX,
        name: "CTRL_GPU_INITIALIZE_CTX",
        unit: RpcUnit::Rm,
        deprecated: false,
        r620_addition: false,
    },
    RpcDescriptor {
        id: function::CTRL_VASPACE_COPY_SERVER_RESERVED_PDES,
        name: "CTRL_VASPACE_COPY_SERVER_RESERVED_PDES",
        unit: RpcUnit::Rm,
        deprecated: false,
        r620_addition: false,
    },
    RpcDescriptor {
        id: function::CTRL_FIFO_CLEAR_FAULTED_BIT,
        name: "CTRL_FIFO_CLEAR_FAULTED_BIT",
        unit: RpcUnit::Rm,
        deprecated: false,
        r620_addition: false,
    },
    RpcDescriptor {
        id: function::CTRL_GET_LATEST_ECC_ADDRESSES,
        name: "CTRL_GET_LATEST_ECC_ADDRESSES",
        unit: RpcUnit::Rm,
        deprecated: false,
        r620_addition: false,
    },
    RpcDescriptor {
        id: function::CTRL_MC_SERVICE_INTERRUPTS,
        name: "CTRL_MC_SERVICE_INTERRUPTS",
        unit: RpcUnit::Rm,
        deprecated: false,
        r620_addition: false,
    },
    RpcDescriptor {
        id: function::CTRL_DMA_SET_DEFAULT_VASPACE,
        name: "CTRL_DMA_SET_DEFAULT_VASPACE",
        unit: RpcUnit::Rm,
        deprecated: false,
        r620_addition: false,
    },
    RpcDescriptor {
        id: function::CTRL_GET_CE_PCE_MASK,
        name: "CTRL_GET_CE_PCE_MASK",
        unit: RpcUnit::Rm,
        deprecated: false,
        r620_addition: false,
    },
    RpcDescriptor {
        id: function::CTRL_GET_ZBC_CLEAR_TABLE_ENTRY,
        name: "CTRL_GET_ZBC_CLEAR_TABLE_ENTRY",
        unit: RpcUnit::Rm,
        deprecated: false,
        r620_addition: false,
    },
    RpcDescriptor {
        id: function::CTRL_GET_NVLINK_PEER_ID_MASK,
        name: "CTRL_GET_NVLINK_PEER_ID_MASK",
        unit: RpcUnit::Rm,
        deprecated: true,
        r620_addition: false,
    },
    RpcDescriptor {
        id: function::CTRL_GET_NVLINK_STATUS,
        name: "CTRL_GET_NVLINK_STATUS",
        unit: RpcUnit::Rm,
        deprecated: false,
        r620_addition: false,
    },
    RpcDescriptor {
        id: function::CTRL_GET_P2P_CAPS,
        name: "CTRL_GET_P2P_CAPS",
        unit: RpcUnit::Rm,
        deprecated: false,
        r620_addition: false,
    },
    RpcDescriptor {
        id: function::CTRL_GET_P2P_CAPS_MATRIX,
        name: "CTRL_GET_P2P_CAPS_MATRIX",
        unit: RpcUnit::Rm,
        deprecated: false,
        r620_addition: false,
    },
    RpcDescriptor {
        id: function::RESERVED_0,
        name: "RESERVED_0",
        unit: RpcUnit::Rm,
        deprecated: false,
        r620_addition: false,
    },
    RpcDescriptor {
        id: function::CTRL_RESERVE_PM_AREA_SMPC,
        name: "CTRL_RESERVE_PM_AREA_SMPC",
        unit: RpcUnit::Rm,
        deprecated: false,
        r620_addition: false,
    },
    RpcDescriptor {
        id: function::CTRL_RESERVE_HWPM_LEGACY,
        name: "CTRL_RESERVE_HWPM_LEGACY",
        unit: RpcUnit::Rm,
        deprecated: false,
        r620_addition: false,
    },
    RpcDescriptor {
        id: function::CTRL_B0CC_EXEC_REG_OPS,
        name: "CTRL_B0CC_EXEC_REG_OPS",
        unit: RpcUnit::Rm,
        deprecated: false,
        r620_addition: false,
    },
    RpcDescriptor {
        id: function::CTRL_BIND_PM_RESOURCES,
        name: "CTRL_BIND_PM_RESOURCES",
        unit: RpcUnit::Rm,
        deprecated: false,
        r620_addition: false,
    },
    RpcDescriptor {
        id: function::CTRL_DBG_SUSPEND_CONTEXT,
        name: "CTRL_DBG_SUSPEND_CONTEXT",
        unit: RpcUnit::Rm,
        deprecated: false,
        r620_addition: false,
    },
    RpcDescriptor {
        id: function::CTRL_DBG_RESUME_CONTEXT,
        name: "CTRL_DBG_RESUME_CONTEXT",
        unit: RpcUnit::Rm,
        deprecated: false,
        r620_addition: false,
    },
    RpcDescriptor {
        id: function::CTRL_DBG_EXEC_REG_OPS,
        name: "CTRL_DBG_EXEC_REG_OPS",
        unit: RpcUnit::Rm,
        deprecated: false,
        r620_addition: false,
    },
    RpcDescriptor {
        id: function::CTRL_DBG_SET_MODE_MMU_DEBUG,
        name: "CTRL_DBG_SET_MODE_MMU_DEBUG",
        unit: RpcUnit::Rm,
        deprecated: false,
        r620_addition: false,
    },
    RpcDescriptor {
        id: function::CTRL_DBG_READ_SINGLE_SM_ERROR_STATE,
        name: "CTRL_DBG_READ_SINGLE_SM_ERROR_STATE",
        unit: RpcUnit::Rm,
        deprecated: false,
        r620_addition: false,
    },
    RpcDescriptor {
        id: function::CTRL_DBG_CLEAR_SINGLE_SM_ERROR_STATE,
        name: "CTRL_DBG_CLEAR_SINGLE_SM_ERROR_STATE",
        unit: RpcUnit::Rm,
        deprecated: false,
        r620_addition: false,
    },
    RpcDescriptor {
        id: function::CTRL_DBG_SET_MODE_ERRBAR_DEBUG,
        name: "CTRL_DBG_SET_MODE_ERRBAR_DEBUG",
        unit: RpcUnit::Rm,
        deprecated: false,
        r620_addition: false,
    },
    RpcDescriptor {
        id: function::CTRL_DBG_SET_NEXT_STOP_TRIGGER_TYPE,
        name: "CTRL_DBG_SET_NEXT_STOP_TRIGGER_TYPE",
        unit: RpcUnit::Rm,
        deprecated: false,
        r620_addition: false,
    },
    RpcDescriptor {
        id: function::CTRL_ALLOC_PMA_STREAM,
        name: "CTRL_ALLOC_PMA_STREAM",
        unit: RpcUnit::Rm,
        deprecated: false,
        r620_addition: false,
    },
    RpcDescriptor {
        id: function::CTRL_PMA_STREAM_UPDATE_GET_PUT,
        name: "CTRL_PMA_STREAM_UPDATE_GET_PUT",
        unit: RpcUnit::Rm,
        deprecated: false,
        r620_addition: false,
    },
    RpcDescriptor {
        id: function::CTRL_FB_GET_INFO_V2,
        name: "CTRL_FB_GET_INFO_V2",
        unit: RpcUnit::Rm,
        deprecated: false,
        r620_addition: false,
    },
    RpcDescriptor {
        id: function::CTRL_FIFO_SET_CHANNEL_PROPERTIES,
        name: "CTRL_FIFO_SET_CHANNEL_PROPERTIES",
        unit: RpcUnit::Rm,
        deprecated: false,
        r620_addition: false,
    },
    RpcDescriptor {
        id: function::CTRL_GR_GET_CTX_BUFFER_INFO,
        name: "CTRL_GR_GET_CTX_BUFFER_INFO",
        unit: RpcUnit::Rm,
        deprecated: false,
        r620_addition: false,
    },
    RpcDescriptor {
        id: function::CTRL_KGR_GET_CTX_BUFFER_PTES,
        name: "CTRL_KGR_GET_CTX_BUFFER_PTES",
        unit: RpcUnit::Rm,
        deprecated: false,
        r620_addition: false,
    },
    RpcDescriptor {
        id: function::CTRL_GPU_EVICT_CTX,
        name: "CTRL_GPU_EVICT_CTX",
        unit: RpcUnit::Rm,
        deprecated: false,
        r620_addition: false,
    },
    RpcDescriptor {
        id: function::CTRL_FB_GET_FS_INFO,
        name: "CTRL_FB_GET_FS_INFO",
        unit: RpcUnit::Rm,
        deprecated: false,
        r620_addition: false,
    },
    RpcDescriptor {
        id: function::CTRL_GRMGR_GET_GR_FS_INFO,
        name: "CTRL_GRMGR_GET_GR_FS_INFO",
        unit: RpcUnit::Rm,
        deprecated: false,
        r620_addition: false,
    },
    RpcDescriptor {
        id: function::CTRL_STOP_CHANNEL,
        name: "CTRL_STOP_CHANNEL",
        unit: RpcUnit::Rm,
        deprecated: false,
        r620_addition: false,
    },
    RpcDescriptor {
        id: function::CTRL_GR_PC_SAMPLING_MODE,
        name: "CTRL_GR_PC_SAMPLING_MODE",
        unit: RpcUnit::Rm,
        deprecated: false,
        r620_addition: false,
    },
    RpcDescriptor {
        id: function::CTRL_PERF_RATED_TDP_GET_STATUS,
        name: "CTRL_PERF_RATED_TDP_GET_STATUS",
        unit: RpcUnit::Rm,
        deprecated: false,
        r620_addition: false,
    },
    RpcDescriptor {
        id: function::CTRL_PERF_RATED_TDP_SET_CONTROL,
        name: "CTRL_PERF_RATED_TDP_SET_CONTROL",
        unit: RpcUnit::Rm,
        deprecated: false,
        r620_addition: false,
    },
    RpcDescriptor {
        id: function::CTRL_FREE_PMA_STREAM,
        name: "CTRL_FREE_PMA_STREAM",
        unit: RpcUnit::Rm,
        deprecated: false,
        r620_addition: false,
    },
    RpcDescriptor {
        id: function::CTRL_TIMER_SET_GR_TICK_FREQ,
        name: "CTRL_TIMER_SET_GR_TICK_FREQ",
        unit: RpcUnit::Rm,
        deprecated: false,
        r620_addition: false,
    },
    RpcDescriptor {
        id: function::CTRL_FIFO_SETUP_VF_ZOMBIE_SUBCTX_PDB,
        name: "CTRL_FIFO_SETUP_VF_ZOMBIE_SUBCTX_PDB",
        unit: RpcUnit::Rm,
        deprecated: false,
        r620_addition: false,
    },
    RpcDescriptor {
        id: function::GET_CONSOLIDATED_GR_STATIC_INFO,
        name: "GET_CONSOLIDATED_GR_STATIC_INFO",
        unit: RpcUnit::Rm,
        deprecated: false,
        r620_addition: false,
    },
    RpcDescriptor {
        id: function::CTRL_DBG_SET_SINGLE_SM_SINGLE_STEP,
        name: "CTRL_DBG_SET_SINGLE_SM_SINGLE_STEP",
        unit: RpcUnit::Rm,
        deprecated: false,
        r620_addition: false,
    },
    RpcDescriptor {
        id: function::CTRL_GR_GET_TPC_PARTITION_MODE,
        name: "CTRL_GR_GET_TPC_PARTITION_MODE",
        unit: RpcUnit::Rm,
        deprecated: false,
        r620_addition: false,
    },
    RpcDescriptor {
        id: function::CTRL_GR_SET_TPC_PARTITION_MODE,
        name: "CTRL_GR_SET_TPC_PARTITION_MODE",
        unit: RpcUnit::Rm,
        deprecated: false,
        r620_addition: false,
    },
    RpcDescriptor {
        id: function::UVM_PAGING_CHANNEL_ALLOCATE,
        name: "UVM_PAGING_CHANNEL_ALLOCATE",
        unit: RpcUnit::Other,
        deprecated: false,
        r620_addition: false,
    },
    RpcDescriptor {
        id: function::UVM_PAGING_CHANNEL_DESTROY,
        name: "UVM_PAGING_CHANNEL_DESTROY",
        unit: RpcUnit::Other,
        deprecated: false,
        r620_addition: false,
    },
    RpcDescriptor {
        id: function::UVM_PAGING_CHANNEL_MAP,
        name: "UVM_PAGING_CHANNEL_MAP",
        unit: RpcUnit::Other,
        deprecated: false,
        r620_addition: false,
    },
    RpcDescriptor {
        id: function::UVM_PAGING_CHANNEL_UNMAP,
        name: "UVM_PAGING_CHANNEL_UNMAP",
        unit: RpcUnit::Other,
        deprecated: false,
        r620_addition: false,
    },
    RpcDescriptor {
        id: function::UVM_PAGING_CHANNEL_PUSH_STREAM,
        name: "UVM_PAGING_CHANNEL_PUSH_STREAM",
        unit: RpcUnit::Other,
        deprecated: false,
        r620_addition: false,
    },
    RpcDescriptor {
        id: function::UVM_PAGING_CHANNEL_SET_HANDLES,
        name: "UVM_PAGING_CHANNEL_SET_HANDLES",
        unit: RpcUnit::Other,
        deprecated: false,
        r620_addition: false,
    },
    RpcDescriptor {
        id: function::UVM_METHOD_STREAM_GUEST_PAGES_OPERATION,
        name: "UVM_METHOD_STREAM_GUEST_PAGES_OPERATION",
        unit: RpcUnit::Other,
        deprecated: false,
        r620_addition: false,
    },
    RpcDescriptor {
        id: function::CTRL_INTERNAL_QUIESCE_PMA_CHANNEL,
        name: "CTRL_INTERNAL_QUIESCE_PMA_CHANNEL",
        unit: RpcUnit::Rm,
        deprecated: false,
        r620_addition: false,
    },
    RpcDescriptor {
        id: function::DCE_RM_INIT,
        name: "DCE_RM_INIT",
        unit: RpcUnit::Rm,
        deprecated: false,
        r620_addition: false,
    },
    RpcDescriptor {
        id: function::REGISTER_VIRTUAL_EVENT_BUFFER,
        name: "REGISTER_VIRTUAL_EVENT_BUFFER",
        unit: RpcUnit::Rm,
        deprecated: false,
        r620_addition: false,
    },
    RpcDescriptor {
        id: function::CTRL_EVENT_BUFFER_UPDATE_GET,
        name: "CTRL_EVENT_BUFFER_UPDATE_GET",
        unit: RpcUnit::Rm,
        deprecated: false,
        r620_addition: false,
    },
    RpcDescriptor {
        id: function::GET_PLCABLE_ADDRESS_KIND,
        name: "GET_PLCABLE_ADDRESS_KIND",
        unit: RpcUnit::Rm,
        deprecated: false,
        r620_addition: false,
    },
    RpcDescriptor {
        id: function::CTRL_PERF_LIMITS_SET_STATUS_V2,
        name: "CTRL_PERF_LIMITS_SET_STATUS_V2",
        unit: RpcUnit::Rm,
        deprecated: false,
        r620_addition: false,
    },
    RpcDescriptor {
        id: function::CTRL_INTERNAL_SRIOV_PROMOTE_PMA_STREAM,
        name: "CTRL_INTERNAL_SRIOV_PROMOTE_PMA_STREAM",
        unit: RpcUnit::Rm,
        deprecated: false,
        r620_addition: false,
    },
    RpcDescriptor {
        id: function::CTRL_GET_MMU_DEBUG_MODE,
        name: "CTRL_GET_MMU_DEBUG_MODE",
        unit: RpcUnit::Rm,
        deprecated: false,
        r620_addition: false,
    },
    RpcDescriptor {
        id: function::CTRL_INTERNAL_PROMOTE_FAULT_METHOD_BUFFERS,
        name: "CTRL_INTERNAL_PROMOTE_FAULT_METHOD_BUFFERS",
        unit: RpcUnit::Rm,
        deprecated: false,
        r620_addition: false,
    },
    RpcDescriptor {
        id: function::CTRL_FLCN_GET_CTX_BUFFER_SIZE,
        name: "CTRL_FLCN_GET_CTX_BUFFER_SIZE",
        unit: RpcUnit::Rm,
        deprecated: false,
        r620_addition: false,
    },
    RpcDescriptor {
        id: function::CTRL_FLCN_GET_CTX_BUFFER_INFO,
        name: "CTRL_FLCN_GET_CTX_BUFFER_INFO",
        unit: RpcUnit::Rm,
        deprecated: false,
        r620_addition: false,
    },
    RpcDescriptor {
        id: function::DISABLE_CHANNELS,
        name: "DISABLE_CHANNELS",
        unit: RpcUnit::Rm,
        deprecated: false,
        r620_addition: false,
    },
    RpcDescriptor {
        id: function::CTRL_FABRIC_MEMORY_DESCRIBE,
        name: "CTRL_FABRIC_MEMORY_DESCRIBE",
        unit: RpcUnit::Rm,
        deprecated: false,
        r620_addition: false,
    },
    RpcDescriptor {
        id: function::CTRL_FABRIC_MEM_STATS,
        name: "CTRL_FABRIC_MEM_STATS",
        unit: RpcUnit::Rm,
        deprecated: false,
        r620_addition: false,
    },
    RpcDescriptor {
        id: function::SAVE_HIBERNATION_DATA,
        name: "SAVE_HIBERNATION_DATA",
        unit: RpcUnit::Rm,
        deprecated: false,
        r620_addition: false,
    },
    RpcDescriptor {
        id: function::RESTORE_HIBERNATION_DATA,
        name: "RESTORE_HIBERNATION_DATA",
        unit: RpcUnit::Rm,
        deprecated: false,
        r620_addition: false,
    },
    RpcDescriptor {
        id: function::CTRL_INTERNAL_MEMSYS_SET_ZBC_REFERENCED,
        name: "CTRL_INTERNAL_MEMSYS_SET_ZBC_REFERENCED",
        unit: RpcUnit::Rm,
        deprecated: false,
        r620_addition: false,
    },
    RpcDescriptor {
        id: function::CTRL_EXEC_PARTITIONS_CREATE,
        name: "CTRL_EXEC_PARTITIONS_CREATE",
        unit: RpcUnit::Rm,
        deprecated: false,
        r620_addition: false,
    },
    RpcDescriptor {
        id: function::CTRL_EXEC_PARTITIONS_DELETE,
        name: "CTRL_EXEC_PARTITIONS_DELETE",
        unit: RpcUnit::Rm,
        deprecated: false,
        r620_addition: false,
    },
    RpcDescriptor {
        id: function::CTRL_GPFIFO_GET_WORK_SUBMIT_TOKEN,
        name: "CTRL_GPFIFO_GET_WORK_SUBMIT_TOKEN",
        unit: RpcUnit::Rm,
        deprecated: false,
        r620_addition: false,
    },
    RpcDescriptor {
        id: function::CTRL_GPFIFO_SET_WORK_SUBMIT_TOKEN_NOTIF_INDEX,
        name: "CTRL_GPFIFO_SET_WORK_SUBMIT_TOKEN_NOTIF_INDEX",
        unit: RpcUnit::Rm,
        deprecated: false,
        r620_addition: false,
    },
    RpcDescriptor {
        id: function::PMA_SCRUBBER_SHARED_BUFFER_GUEST_PAGES_OPERATION,
        name: "PMA_SCRUBBER_SHARED_BUFFER_GUEST_PAGES_OPERATION",
        unit: RpcUnit::Rm,
        deprecated: false,
        r620_addition: false,
    },
    RpcDescriptor {
        id: function::CTRL_MASTER_GET_VIRTUAL_FUNCTION_ERROR_CONT_INTR_MASK,
        name: "CTRL_MASTER_GET_VIRTUAL_FUNCTION_ERROR_CONT_INTR_MASK",
        unit: RpcUnit::Rm,
        deprecated: false,
        r620_addition: false,
    },
    RpcDescriptor {
        id: function::RESERVED_190,
        name: "RESERVED_190",
        unit: RpcUnit::Rm,
        deprecated: false,
        r620_addition: false,
    },
    RpcDescriptor {
        id: function::CTRL_SUBDEVICE_GET_P2P_CAPS,
        name: "CTRL_SUBDEVICE_GET_P2P_CAPS",
        unit: RpcUnit::Rm,
        deprecated: false,
        r620_addition: false,
    },
    RpcDescriptor {
        id: function::CTRL_BUS_SET_P2P_MAPPING,
        name: "CTRL_BUS_SET_P2P_MAPPING",
        unit: RpcUnit::Rm,
        deprecated: false,
        r620_addition: false,
    },
    RpcDescriptor {
        id: function::CTRL_BUS_UNSET_P2P_MAPPING,
        name: "CTRL_BUS_UNSET_P2P_MAPPING",
        unit: RpcUnit::Rm,
        deprecated: false,
        r620_addition: false,
    },
    RpcDescriptor {
        id: function::CTRL_FLA_SETUP_INSTANCE_MEM_BLOCK,
        name: "CTRL_FLA_SETUP_INSTANCE_MEM_BLOCK",
        unit: RpcUnit::Rm,
        deprecated: false,
        r620_addition: false,
    },
    RpcDescriptor {
        id: function::CTRL_GPU_MIGRATABLE_OPS,
        name: "CTRL_GPU_MIGRATABLE_OPS",
        unit: RpcUnit::Rm,
        deprecated: false,
        r620_addition: false,
    },
    RpcDescriptor {
        id: function::CTRL_GET_TOTAL_HS_CREDITS,
        name: "CTRL_GET_TOTAL_HS_CREDITS",
        unit: RpcUnit::Rm,
        deprecated: false,
        r620_addition: false,
    },
    RpcDescriptor {
        id: function::CTRL_GET_HS_CREDITS,
        name: "CTRL_GET_HS_CREDITS",
        unit: RpcUnit::Rm,
        deprecated: false,
        r620_addition: false,
    },
    RpcDescriptor {
        id: function::CTRL_SET_HS_CREDITS,
        name: "CTRL_SET_HS_CREDITS",
        unit: RpcUnit::Rm,
        deprecated: false,
        r620_addition: false,
    },
    RpcDescriptor {
        id: function::CTRL_PM_AREA_PC_SAMPLER,
        name: "CTRL_PM_AREA_PC_SAMPLER",
        unit: RpcUnit::Rm,
        deprecated: false,
        r620_addition: false,
    },
    RpcDescriptor {
        id: function::INVALIDATE_TLB,
        name: "INVALIDATE_TLB",
        unit: RpcUnit::Rm,
        deprecated: false,
        r620_addition: false,
    },
    RpcDescriptor {
        id: function::CTRL_GPU_QUERY_ECC_STATUS,
        name: "CTRL_GPU_QUERY_ECC_STATUS",
        unit: RpcUnit::Rm,
        deprecated: true,
        r620_addition: false,
    },
    RpcDescriptor {
        id: function::ECC_NOTIFIER_WRITE_ACK,
        name: "ECC_NOTIFIER_WRITE_ACK",
        unit: RpcUnit::Rm,
        deprecated: false,
        r620_addition: false,
    },
    RpcDescriptor {
        id: function::CTRL_DBG_GET_MODE_MMU_DEBUG,
        name: "CTRL_DBG_GET_MODE_MMU_DEBUG",
        unit: RpcUnit::Rm,
        deprecated: false,
        r620_addition: false,
    },
    RpcDescriptor {
        id: function::RM_API_CONTROL,
        name: "RM_API_CONTROL",
        unit: RpcUnit::Rm,
        deprecated: false,
        r620_addition: false,
    },
    RpcDescriptor {
        id: function::CTRL_CMD_INTERNAL_GPU_START_FABRIC_PROBE,
        name: "CTRL_CMD_INTERNAL_GPU_START_FABRIC_PROBE",
        unit: RpcUnit::Rm,
        deprecated: false,
        r620_addition: false,
    },
    RpcDescriptor {
        id: function::CTRL_NVLINK_GET_INBAND_RECEIVED_DATA,
        name: "CTRL_NVLINK_GET_INBAND_RECEIVED_DATA",
        unit: RpcUnit::Rm,
        deprecated: false,
        r620_addition: false,
    },
    RpcDescriptor {
        id: function::GET_STATIC_DATA,
        name: "GET_STATIC_DATA",
        unit: RpcUnit::Rm,
        deprecated: false,
        r620_addition: false,
    },
    RpcDescriptor {
        id: function::RESERVED_208,
        name: "RESERVED_208",
        unit: RpcUnit::Rm,
        deprecated: false,
        r620_addition: false,
    },
    RpcDescriptor {
        id: function::CTRL_GPU_GET_INFO_V2,
        name: "CTRL_GPU_GET_INFO_V2",
        unit: RpcUnit::Rm,
        deprecated: false,
        r620_addition: false,
    },
    RpcDescriptor {
        id: function::GET_BRAND_CAPS,
        name: "GET_BRAND_CAPS",
        unit: RpcUnit::Rm,
        deprecated: false,
        r620_addition: false,
    },
    RpcDescriptor {
        id: function::CTRL_CMD_NVLINK_INBAND_SEND_DATA,
        name: "CTRL_CMD_NVLINK_INBAND_SEND_DATA",
        unit: RpcUnit::Rm,
        deprecated: false,
        r620_addition: false,
    },
    RpcDescriptor {
        id: function::UPDATE_GPM_GUEST_BUFFER_INFO,
        name: "UPDATE_GPM_GUEST_BUFFER_INFO",
        unit: RpcUnit::Rm,
        deprecated: false,
        r620_addition: false,
    },
    RpcDescriptor {
        id: function::CTRL_CMD_INTERNAL_CONTROL_GSP_TRACE,
        name: "CTRL_CMD_INTERNAL_CONTROL_GSP_TRACE",
        unit: RpcUnit::Rm,
        deprecated: false,
        r620_addition: false,
    },
    RpcDescriptor {
        id: function::CTRL_SET_ZBC_STENCIL_CLEAR,
        name: "CTRL_SET_ZBC_STENCIL_CLEAR",
        unit: RpcUnit::Rm,
        deprecated: false,
        r620_addition: false,
    },
    RpcDescriptor {
        id: function::CTRL_SUBDEVICE_GET_VGPU_HEAP_STATS,
        name: "CTRL_SUBDEVICE_GET_VGPU_HEAP_STATS",
        unit: RpcUnit::Rm,
        deprecated: false,
        r620_addition: false,
    },
    RpcDescriptor {
        id: function::CTRL_SUBDEVICE_GET_LIBOS_HEAP_STATS,
        name: "CTRL_SUBDEVICE_GET_LIBOS_HEAP_STATS",
        unit: RpcUnit::Rm,
        deprecated: false,
        r620_addition: false,
    },
    RpcDescriptor {
        id: function::CTRL_DBG_SET_MODE_MMU_GCC_DEBUG,
        name: "CTRL_DBG_SET_MODE_MMU_GCC_DEBUG",
        unit: RpcUnit::Rm,
        deprecated: false,
        r620_addition: false,
    },
    RpcDescriptor {
        id: function::CTRL_DBG_GET_MODE_MMU_GCC_DEBUG,
        name: "CTRL_DBG_GET_MODE_MMU_GCC_DEBUG",
        unit: RpcUnit::Rm,
        deprecated: false,
        r620_addition: false,
    },
    RpcDescriptor {
        id: function::CTRL_RESERVE_HES,
        name: "CTRL_RESERVE_HES",
        unit: RpcUnit::Rm,
        deprecated: false,
        r620_addition: false,
    },
    RpcDescriptor {
        id: function::CTRL_RELEASE_HES,
        name: "CTRL_RELEASE_HES",
        unit: RpcUnit::Rm,
        deprecated: false,
        r620_addition: false,
    },
    RpcDescriptor {
        id: function::CTRL_RESERVE_CCU_PROF,
        name: "CTRL_RESERVE_CCU_PROF",
        unit: RpcUnit::Rm,
        deprecated: false,
        r620_addition: false,
    },
    RpcDescriptor {
        id: function::CTRL_RELEASE_CCU_PROF,
        name: "CTRL_RELEASE_CCU_PROF",
        unit: RpcUnit::Rm,
        deprecated: false,
        r620_addition: false,
    },
    RpcDescriptor {
        id: function::SETUP_HIBERNATION_BUFFER,
        name: "SETUP_HIBERNATION_BUFFER",
        unit: RpcUnit::Rm,
        deprecated: false,
        r620_addition: false,
    },
    RpcDescriptor {
        id: function::CTRL_CMD_GET_CHIPLET_HS_CREDIT_POOL,
        name: "CTRL_CMD_GET_CHIPLET_HS_CREDIT_POOL",
        unit: RpcUnit::Rm,
        deprecated: false,
        r620_addition: false,
    },
    RpcDescriptor {
        id: function::CTRL_CMD_GET_HS_CREDITS_MAPPING,
        name: "CTRL_CMD_GET_HS_CREDITS_MAPPING",
        unit: RpcUnit::Rm,
        deprecated: false,
        r620_addition: false,
    },
    RpcDescriptor {
        id: function::CTRL_EXEC_PARTITIONS_EXPORT,
        name: "CTRL_EXEC_PARTITIONS_EXPORT",
        unit: RpcUnit::Rm,
        deprecated: false,
        r620_addition: false,
    },
    RpcDescriptor {
        id: function::CTRL_CMD_INTERNAL_GPU_CHECK_CTS_ID_VALID,
        name: "CTRL_CMD_INTERNAL_GPU_CHECK_CTS_ID_VALID",
        unit: RpcUnit::Rm,
        deprecated: false,
        r620_addition: false,
    },
    RpcDescriptor {
        id: function::INIT_GSP_TRACE_CRASH_BUFFER,
        name: "INIT_GSP_TRACE_CRASH_BUFFER",
        unit: RpcUnit::Rm,
        deprecated: false,
        r620_addition: true,
    },
    RpcDescriptor {
        id: function::CTRL_GPU_SET_MIGRATION_BLOCK,
        name: "CTRL_GPU_SET_MIGRATION_BLOCK",
        unit: RpcUnit::Rm,
        deprecated: false,
        r620_addition: true,
    },
    RpcDescriptor {
        id: function::CTRL_FIFO_VGPU_SWRUNLIST_SUBMIT,
        name: "CTRL_FIFO_VGPU_SWRUNLIST_SUBMIT",
        unit: RpcUnit::Rm,
        deprecated: false,
        r620_addition: true,
    },
    RpcDescriptor {
        id: function::CTRL_FIFO_VGPU_SWRUNLIST_CHANNEL_UPDATE,
        name: "CTRL_FIFO_VGPU_SWRUNLIST_CHANNEL_UPDATE",
        unit: RpcUnit::Rm,
        deprecated: false,
        r620_addition: true,
    },
    RpcDescriptor {
        id: function::SEND_GUEST_STUN_COMPLETION,
        name: "SEND_GUEST_STUN_COMPLETION",
        unit: RpcUnit::Rm,
        deprecated: false,
        r620_addition: true,
    },
    RpcDescriptor {
        id: function::NUM_FUNCTIONS,
        name: "NUM_FUNCTIONS",
        unit: RpcUnit::Rm,
        deprecated: false,
        r620_addition: true,
    },
];

pub const EVENT_DESCRIPTORS: &[EventDescriptor] = &[
    EventDescriptor {
        id: event::FIRST_EVENT,
        name: "FIRST_EVENT",
        sentinel: true,
        r620_addition: false,
    },
    EventDescriptor {
        id: event::GSP_INIT_DONE,
        name: "GSP_INIT_DONE",
        sentinel: false,
        r620_addition: false,
    },
    EventDescriptor {
        id: event::GSP_RUN_CPU_SEQUENCER,
        name: "GSP_RUN_CPU_SEQUENCER",
        sentinel: false,
        r620_addition: false,
    },
    EventDescriptor {
        id: event::POST_EVENT,
        name: "POST_EVENT",
        sentinel: false,
        r620_addition: false,
    },
    EventDescriptor {
        id: event::RC_TRIGGERED,
        name: "RC_TRIGGERED",
        sentinel: false,
        r620_addition: false,
    },
    EventDescriptor {
        id: event::MMU_FAULT_QUEUED,
        name: "MMU_FAULT_QUEUED",
        sentinel: false,
        r620_addition: false,
    },
    EventDescriptor {
        id: event::OS_ERROR_LOG,
        name: "OS_ERROR_LOG",
        sentinel: false,
        r620_addition: false,
    },
    EventDescriptor {
        id: event::RG_LINE_INTR,
        name: "RG_LINE_INTR",
        sentinel: false,
        r620_addition: false,
    },
    EventDescriptor {
        id: event::GPUACCT_PERFMON_UTIL_SAMPLES,
        name: "GPUACCT_PERFMON_UTIL_SAMPLES",
        sentinel: false,
        r620_addition: false,
    },
    EventDescriptor {
        id: event::SIM_READ,
        name: "SIM_READ",
        sentinel: false,
        r620_addition: false,
    },
    EventDescriptor {
        id: event::SIM_WRITE,
        name: "SIM_WRITE",
        sentinel: false,
        r620_addition: false,
    },
    EventDescriptor {
        id: event::SEMAPHORE_SCHEDULE_CALLBACK,
        name: "SEMAPHORE_SCHEDULE_CALLBACK",
        sentinel: false,
        r620_addition: false,
    },
    EventDescriptor {
        id: event::UCODE_LIBOS_PRINT,
        name: "UCODE_LIBOS_PRINT",
        sentinel: false,
        r620_addition: false,
    },
    EventDescriptor {
        id: event::VGPU_GSP_PLUGIN_TRIGGERED,
        name: "VGPU_GSP_PLUGIN_TRIGGERED",
        sentinel: false,
        r620_addition: false,
    },
    EventDescriptor {
        id: event::PERF_GPU_BOOST_SYNC_LIMITS_CALLBACK,
        name: "PERF_GPU_BOOST_SYNC_LIMITS_CALLBACK",
        sentinel: false,
        r620_addition: false,
    },
    EventDescriptor {
        id: event::PERF_BRIDGELESS_INFO_UPDATE,
        name: "PERF_BRIDGELESS_INFO_UPDATE",
        sentinel: false,
        r620_addition: false,
    },
    EventDescriptor {
        id: event::VGPU_CONFIG,
        name: "VGPU_CONFIG",
        sentinel: false,
        r620_addition: false,
    },
    EventDescriptor {
        id: event::DISPLAY_MODESET,
        name: "DISPLAY_MODESET",
        sentinel: false,
        r620_addition: false,
    },
    EventDescriptor {
        id: event::EXTDEV_INTR_SERVICE,
        name: "EXTDEV_INTR_SERVICE",
        sentinel: false,
        r620_addition: false,
    },
    EventDescriptor {
        id: event::NVLINK_INBAND_RECEIVED_DATA_256,
        name: "NVLINK_INBAND_RECEIVED_DATA_256",
        sentinel: false,
        r620_addition: false,
    },
    EventDescriptor {
        id: event::NVLINK_INBAND_RECEIVED_DATA_512,
        name: "NVLINK_INBAND_RECEIVED_DATA_512",
        sentinel: false,
        r620_addition: false,
    },
    EventDescriptor {
        id: event::NVLINK_INBAND_RECEIVED_DATA_1024,
        name: "NVLINK_INBAND_RECEIVED_DATA_1024",
        sentinel: false,
        r620_addition: false,
    },
    EventDescriptor {
        id: event::NVLINK_INBAND_RECEIVED_DATA_2048,
        name: "NVLINK_INBAND_RECEIVED_DATA_2048",
        sentinel: false,
        r620_addition: false,
    },
    EventDescriptor {
        id: event::NVLINK_INBAND_RECEIVED_DATA_4096,
        name: "NVLINK_INBAND_RECEIVED_DATA_4096",
        sentinel: false,
        r620_addition: false,
    },
    EventDescriptor {
        id: event::TIMED_SEMAPHORE_RELEASE,
        name: "TIMED_SEMAPHORE_RELEASE",
        sentinel: false,
        r620_addition: false,
    },
    EventDescriptor {
        id: event::NVLINK_IS_GPU_DEGRADED,
        name: "NVLINK_IS_GPU_DEGRADED",
        sentinel: false,
        r620_addition: false,
    },
    EventDescriptor {
        id: event::PFM_REQ_HNDLR_STATE_SYNC_CALLBACK,
        name: "PFM_REQ_HNDLR_STATE_SYNC_CALLBACK",
        sentinel: false,
        r620_addition: false,
    },
    EventDescriptor {
        id: event::NVLINK_FAULT_UP,
        name: "NVLINK_FAULT_UP",
        sentinel: false,
        r620_addition: false,
    },
    EventDescriptor {
        id: event::GSP_LOCKDOWN_NOTICE,
        name: "GSP_LOCKDOWN_NOTICE",
        sentinel: false,
        r620_addition: false,
    },
    EventDescriptor {
        id: event::MIG_CI_CONFIG_UPDATE,
        name: "MIG_CI_CONFIG_UPDATE",
        sentinel: false,
        r620_addition: false,
    },
    EventDescriptor {
        id: event::UPDATE_GSP_TRACE,
        name: "UPDATE_GSP_TRACE",
        sentinel: false,
        r620_addition: false,
    },
    EventDescriptor {
        id: event::NVLINK_FATAL_ERROR_RECOVERY,
        name: "NVLINK_FATAL_ERROR_RECOVERY",
        sentinel: false,
        r620_addition: false,
    },
    EventDescriptor {
        id: event::GSP_POST_NOCAT_RECORD,
        name: "GSP_POST_NOCAT_RECORD",
        sentinel: false,
        r620_addition: false,
    },
    EventDescriptor {
        id: event::FECS_ERROR,
        name: "FECS_ERROR",
        sentinel: false,
        r620_addition: false,
    },
    EventDescriptor {
        id: event::RECOVERY_ACTION,
        name: "RECOVERY_ACTION",
        sentinel: false,
        r620_addition: false,
    },
    EventDescriptor {
        id: event::TRIGGER_BUGCHECK,
        name: "TRIGGER_BUGCHECK",
        sentinel: false,
        r620_addition: true,
    },
    EventDescriptor {
        id: event::BIND_BAR2,
        name: "BIND_BAR2",
        sentinel: false,
        r620_addition: true,
    },
    EventDescriptor {
        id: event::FORCED_DRIVER_SHUTDOWN,
        name: "FORCED_DRIVER_SHUTDOWN",
        sentinel: false,
        r620_addition: true,
    },
    EventDescriptor {
        id: event::GSP_LOAD_EXEC_GENERIC_BOOTLOADER,
        name: "GSP_LOAD_EXEC_GENERIC_BOOTLOADER",
        sentinel: false,
        r620_addition: true,
    },
    EventDescriptor {
        id: event::GSP_LOAD_EXEC_HS_BINARY,
        name: "GSP_LOAD_EXEC_HS_BINARY",
        sentinel: false,
        r620_addition: true,
    },
    EventDescriptor {
        id: event::UPDATE_GRID_DISPLAYLESS_PARAMS,
        name: "UPDATE_GRID_DISPLAYLESS_PARAMS",
        sentinel: false,
        r620_addition: true,
    },
    EventDescriptor {
        id: event::PMU_HALTED,
        name: "PMU_HALTED",
        sentinel: false,
        r620_addition: true,
    },
    EventDescriptor {
        id: event::ECC_POSSIBLE_ERR_FAST_PATH,
        name: "ECC_POSSIBLE_ERR_FAST_PATH",
        sentinel: false,
        r620_addition: true,
    },
    EventDescriptor {
        id: event::NVLINK_TRAFFIC_QUIESCE_NOTIFY,
        name: "NVLINK_TRAFFIC_QUIESCE_NOTIFY",
        sentinel: false,
        r620_addition: true,
    },
    EventDescriptor {
        id: event::GPU_GFM_STATE_CHANGE,
        name: "GPU_GFM_STATE_CHANGE",
        sentinel: false,
        r620_addition: true,
    },
    EventDescriptor {
        id: event::NVLINK_ABM_FABRIC_HEALTH_MASK_UPDATE,
        name: "NVLINK_ABM_FABRIC_HEALTH_MASK_UPDATE",
        sentinel: false,
        r620_addition: true,
    },
    EventDescriptor {
        id: event::NUM_EVENTS,
        name: "NUM_EVENTS",
        sentinel: true,
        r620_addition: true,
    },
];

/// Looks up a registered `NV_VGPU_MSG_FUNCTION_*` descriptor by opcode.
pub fn lookup_rpc(id: u32) -> Option<&'static RpcDescriptor> {
    let mut i = 0;
    while i < RPC_DESCRIPTORS.len() {
        if RPC_DESCRIPTORS[i].id == id {
            return Some(&RPC_DESCRIPTORS[i]);
        }
        i += 1;
    }
    None
}

/// Looks up a registered `NV_VGPU_MSG_EVENT_*` descriptor by event ID.
pub fn lookup_event(id: u32) -> Option<&'static EventDescriptor> {
    let mut i = 0;
    while i < EVENT_DESCRIPTORS.len() {
        if EVENT_DESCRIPTORS[i].id == id {
            return Some(&EVENT_DESCRIPTORS[i]);
        }
        i += 1;
    }
    None
}

/// A whole `u32` at `off`, or 0 when it does not lie inside `buf`.
#[inline]
fn rd_u32_le(buf: &[u8], off: usize) -> u32 {
    crate::le::get::u32(buf, off).unwrap_or(0)
}

/// Encodes any registered `NV_VGPU_MSG_FUNCTION_*` RPC into `out` using the 32-byte
/// `rpc_message_header_v` wire format. Preserves `rpc_result_private` and `spare`/`cpuRmGfid`.
/// Returns total encoded bytes.
pub fn encode_rpc_message(
    function_id: u32,
    sequence: u32,
    rpc_result: u32,
    rpc_result_private: u32,
    spare: u32,
    payload: &[u8],
    out: &mut [u8],
) -> Result<usize, CodecError> {
    if lookup_rpc(function_id).is_none() {
        return Err(CodecError::UnknownFunction);
    }
    if function_id == function::NUM_FUNCTIONS {
        return Err(CodecError::SentinelId);
    }
    let total = RPC_HEADER_BYTES
        .checked_add(payload.len())
        .ok_or(CodecError::BadLength)?;
    if total > out.len() || total > u32::MAX as usize {
        return Err(CodecError::BufferTooSmall);
    }
    put_u32(out, 0x00, RPC_HEADER_VERSION);
    put_u32(out, 0x04, RPC_SIGNATURE);
    put_u32(out, 0x08, total as u32);
    put_u32(out, 0x0c, function_id);
    put_u32(out, 0x10, rpc_result);
    put_u32(out, 0x14, rpc_result_private);
    put_u32(out, 0x18, sequence);
    put_u32(out, 0x1c, spare);
    crate::le::idx::copy(
        &mut out[RPC_HEADER_BYTES..RPC_HEADER_BYTES + payload.len()],
        payload,
    );
    Ok(total)
}

/// Decodes a 32-byte `rpc_message_header_v` + payload slice from `msg`, validating
/// header version, signature, declared length, and non-sentinel function/event membership.
pub fn decode_rpc_message(msg: &[u8]) -> Result<(RpcWireHeader, &[u8]), CodecError> {
    if msg.len() < RPC_HEADER_BYTES {
        return Err(CodecError::BufferTooSmall);
    }
    let header_version = rd_u32_le(msg, 0x00);
    let signature = rd_u32_le(msg, 0x04);
    let length = rd_u32_le(msg, 0x08);
    let function = rd_u32_le(msg, 0x0c);
    let rpc_result = rd_u32_le(msg, 0x10);
    let rpc_result_private = rd_u32_le(msg, 0x14);
    let sequence = rd_u32_le(msg, 0x18);
    let spare = rd_u32_le(msg, 0x1c);
    if header_version != RPC_HEADER_VERSION {
        return Err(CodecError::BadVersion);
    }
    if signature != RPC_SIGNATURE {
        return Err(CodecError::BadSignature);
    }
    let len_usize = length as usize;
    if len_usize < RPC_HEADER_BYTES || len_usize > msg.len() {
        return Err(CodecError::BadLength);
    }
    if function == function::NUM_FUNCTIONS {
        return Err(CodecError::SentinelId);
    }
    if let Some(ev) = lookup_event(function) {
        if ev.sentinel {
            return Err(CodecError::SentinelId);
        }
    } else if lookup_rpc(function).is_none() {
        return Err(CodecError::UnknownFunction);
    }
    let hdr = RpcWireHeader {
        header_version,
        signature,
        length,
        function,
        rpc_result,
        rpc_result_private,
        sequence,
        spare,
    };
    Ok((hdr, &msg[RPC_HEADER_BYTES..len_usize]))
}

/// Decodes and classifies any non-sentinel `NV_VGPU_MSG_EVENT_*` async event from GSP-RM.
pub fn decode_async_event(
    event_id: u32,
    payload: &[u8],
) -> Result<DecodedAsyncEvent<'_>, CodecError> {
    let Some(desc) = lookup_event(event_id) else {
        return Err(CodecError::UnknownEvent);
    };
    if desc.sentinel {
        return Err(CodecError::SentinelId);
    }
    let decoded = match event_id {
        event::GSP_INIT_DONE => DecodedAsyncEvent::GspInitDone { payload },
        event::GSP_RUN_CPU_SEQUENCER => DecodedAsyncEvent::RunCpuSequencer { payload },
        event::POST_EVENT => {
            if payload.len() < 16 {
                return Err(CodecError::TruncatedPayload);
            }
            DecodedAsyncEvent::PostEvent {
                client: rd_u32_le(payload, 0),
                object: rd_u32_le(payload, 4),
                notify_index: rd_u32_le(payload, 8),
                info32: rd_u32_le(payload, 12),
                payload,
            }
        }
        event::RC_TRIGGERED => {
            if payload.len() < 20 {
                return Err(CodecError::TruncatedPayload);
            }
            // OpenRM 580.178.04 `rpc_rc_triggered_v17_02`:
            // +0x00 nv2080EngineType, +0x04 chid, +0x08 gfid, +0x0c exceptLevel, +0x10 exceptType.
            DecodedAsyncEvent::RcTriggered {
                engine_type: rd_u32_le(payload, 0),
                chid: rd_u32_le(payload, 4),
                except_type: rd_u32_le(payload, 16),
                payload,
            }
        }
        event::MMU_FAULT_QUEUED => DecodedAsyncEvent::MmuFaultQueued { payload },
        event::OS_ERROR_LOG => {
            if payload.len() < 16 {
                return Err(CodecError::TruncatedPayload);
            }
            // OpenRM 580.178.04 `rpc_os_error_log_v17_00`:
            // +0x00 exceptType, +0x04 preemptiveRemovalPreviousXid, +0x08 runlistId, +0x0c chid.
            DecodedAsyncEvent::OsErrorLog {
                except_type: rd_u32_le(payload, 0),
                runlist_id: rd_u32_le(payload, 8),
                chid: rd_u32_le(payload, 12),
                payload,
            }
        }
        event::UCODE_LIBOS_PRINT => DecodedAsyncEvent::UcodeLibosPrint { payload },
        event::DISPLAY_MODESET => DecodedAsyncEvent::DisplayModeset { payload },
        event::PMU_HALTED => DecodedAsyncEvent::PmuHalted { payload },
        event::ECC_POSSIBLE_ERR_FAST_PATH => DecodedAsyncEvent::EccPossibleErrFastPath { payload },
        _ => DecodedAsyncEvent::Registered { desc, payload },
    };
    Ok(decoded)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_rpc_functions_encode_decode_roundtrip() {
        assert_eq!(RPC_DESCRIPTORS.len(), 234);
        let mut buf = [0u8; 64];
        for (idx, desc) in RPC_DESCRIPTORS.iter().enumerate() {
            assert_eq!(lookup_rpc(desc.id), Some(desc));
            let payload = [idx as u8, (desc.id & 0xff) as u8, 0xaa, 0x55];
            if desc.id == function::NUM_FUNCTIONS {
                assert_eq!(
                    encode_rpc_message(
                        desc.id,
                        idx as u32,
                        0xffff_ffff,
                        0xffff_ffff,
                        0,
                        &payload,
                        &mut buf
                    ),
                    Err(CodecError::SentinelId)
                );
                continue;
            }
            let n = encode_rpc_message(
                desc.id,
                idx as u32,
                0xffff_ffff,
                0xffff_ffff,
                7,
                &payload,
                &mut buf,
            )
            .expect("encode registered RPC");
            assert_eq!(n, RPC_HEADER_BYTES + payload.len());
            let (hdr, out_payload) = decode_rpc_message(&buf[..n]).expect("decode registered RPC");
            assert_eq!(hdr.header_version, RPC_HEADER_VERSION);
            assert_eq!(hdr.signature, RPC_SIGNATURE);
            assert_eq!(hdr.function, desc.id);
            assert_eq!(hdr.rpc_result, 0xffff_ffff);
            assert_eq!(hdr.rpc_result_private, 0xffff_ffff);
            assert_eq!(hdr.sequence, idx as u32);
            assert_eq!(hdr.spare, 7);
            assert_eq!(out_payload, &payload);
        }
        // Unknown function, bad version, corrupt signature, and truncated buffer fail closed.
        assert_eq!(
            encode_rpc_message(0xffff, 0, 0, 0, 0, &[], &mut buf),
            Err(CodecError::UnknownFunction)
        );
        assert_eq!(
            decode_rpc_message(&buf[..12]),
            Err(CodecError::BufferTooSmall)
        );
        buf[0] ^= 0xff;
        assert_eq!(decode_rpc_message(&buf[..36]), Err(CodecError::BadVersion));
        buf[0] ^= 0xff;
        buf[4] ^= 0xff;
        assert_eq!(
            decode_rpc_message(&buf[..36]),
            Err(CodecError::BadSignature)
        );
    }

    #[test]
    fn all_async_events_decode_and_classify() {
        assert_eq!(EVENT_DESCRIPTORS.len(), 47);
        let payload = [
            0x01, 0x00, 0x00, 0x00, // +0x00
            0x02, 0x00, 0x00, 0x00, // +0x04
            0x03, 0x00, 0x00, 0x00, // +0x08
            0x04, 0x00, 0x00, 0x00, // +0x0c
            0x05, 0x00, 0x00, 0x00, // +0x10
        ];
        for desc in EVENT_DESCRIPTORS {
            assert_eq!(lookup_event(desc.id), Some(desc));
            if desc.sentinel {
                assert_eq!(
                    decode_async_event(desc.id, &payload),
                    Err(CodecError::SentinelId)
                );
                continue;
            }
            let ev = decode_async_event(desc.id, &payload).expect("decode registered event");
            match desc.id {
                event::POST_EVENT => assert_eq!(
                    ev,
                    DecodedAsyncEvent::PostEvent {
                        client: 1,
                        object: 2,
                        notify_index: 3,
                        info32: 4,
                        payload: &payload,
                    }
                ),
                event::RC_TRIGGERED => assert_eq!(
                    ev,
                    DecodedAsyncEvent::RcTriggered {
                        engine_type: 1,
                        chid: 2,
                        except_type: 5,
                        payload: &payload,
                    }
                ),
                event::OS_ERROR_LOG => assert_eq!(
                    ev,
                    DecodedAsyncEvent::OsErrorLog {
                        except_type: 1,
                        runlist_id: 3,
                        chid: 4,
                        payload: &payload,
                    }
                ),
                event::GSP_INIT_DONE => {
                    assert_eq!(ev, DecodedAsyncEvent::GspInitDone { payload: &payload })
                }
                _ => {}
            }
        }
        // Truncated typed event payloads fail closed.
        assert_eq!(
            decode_async_event(event::POST_EVENT, &payload[..12]),
            Err(CodecError::TruncatedPayload)
        );
        assert_eq!(
            decode_async_event(event::RC_TRIGGERED, &payload[..16]),
            Err(CodecError::TruncatedPayload)
        );
        assert_eq!(
            decode_async_event(event::OS_ERROR_LOG, &payload[..12]),
            Err(CodecError::TruncatedPayload)
        );
        assert_eq!(
            decode_async_event(0x9999, &payload),
            Err(CodecError::UnknownEvent)
        );
    }
}
