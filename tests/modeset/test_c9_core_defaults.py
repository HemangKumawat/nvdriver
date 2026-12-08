#!/usr/bin/env python3
"""Host test: Blackwell/Hopper (NVC97D/NVCA7D) Core-channel paths in nvidia_rs_modeset.c.

GB20x GSP-RM rejects +0x180 (CONTEXT_DMA_CRC on C37D..C77D) as RESERVED_METHOD:
  CMDre 00002180 00080058 3   observed on RTX 5070 Ti (GB203) before the fix [T]
C9/CA program CRC surfaces through SURFACE_ADDRESS_HI/LO_CRC instead, so CRC capture stays
off there (and DRM reports CRC32 unsupported). Scanout must also accept a resolved VRAM
offset of 0 (GB203 fbcon lives there) while still refusing unresolved vidmem / sysmem 0.

The C67D+ window/head usage bounds, cursor FORMAT and EXT_PACKET_WIN defaults that GB20x
also needs come from #1027 (`>= 0xc67d`); NVC97D/NVCA7D use the NVC67D field layouts.
"""
import re
import unittest
from pathlib import Path

SRC = Path(__file__).resolve().parents[2] / "kernel-open/nvidia-modeset/nvidia_rs_modeset.c"


class C9CoreDefaults(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.src = SRC.read_text()

    def test_no_ctxdma_crc_on_c9(self):
        for m in re.finditer(r"hbase \+ NVDISP_HEAD_SET_CONTEXT_DMA_CRC", self.src):
            ctx = self.src[max(0, m.start() - 600):m.start()]
            self.assertIn("nvdisp_core_is_c9plus(dev)", ctx,
                          "CONTEXT_DMA_CRC (+0x180) emitted without a C9+ guard")

    def test_vram_offset_zero_is_scanout_capable(self):
        self.assertRegex(
            self.src,
            r"window_channel_class >= 0xc97eU && !is_vid && addr == 0ULL\)\s*goto out_cursor_imm;",
        )


if __name__ == "__main__":
    unittest.main()
