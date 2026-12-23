"""Regression guard for PR #1548 R620 NVKMS ioctl remap and flip validation.

Verifies two invariants directly against kernel-open/nvidia-modeset/nvidia_rs_modeset.c:
1. When a modeset fd is in R620 mode (f->is_r620), R620 ioctl IDs 13..61 shift by +1,
   ID 62 maps to NV_RS_KMS_CMD_FRAMEBUFFER_CONSOLE_DISABLED (65), and any R620 ID > 62
   (including removed R580 IDs 63/64/65) is rejected with -EINVAL rather than falling through.
2. nv_rs_modeset_flip passes the real userspace p->size directly to the Rust flip validator
   (nv_rs_nvkms_validate_flip_620 for R620, nv_rs_nvkms_validate_flip_580 for R580) without
   rewriting a 3104-byte R620 payload size to 3112.
"""

import re
import shutil
import subprocess
import tempfile
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
MODESET_SOURCE = ROOT / "kernel-open/nvidia-modeset/nvidia_rs_modeset.c"


def strip_c_comments(source: str) -> str:
    return re.sub(r"/\*.*?\*/|//[^\n]*", "", source, flags=re.DOTALL)


def function_body(source: str, signature: str) -> str:
    start = source.index(signature)
    return source[start : source.index("\n}\n", start) + 3]


def extract_r620_remap_block(ioctl_body: str) -> str:
    marker = "bool r620 = READ_ONCE(f->wire_abi) == NV_RS_KMS_WIRE_ABI_R620;"
    start = ioctl_body.index(marker)
    if_start = ioctl_body.index("if (r620) {", start)
    depth = 0
    for idx in range(if_start, len(ioctl_body)):
        ch = ioctl_body[idx]
        if ch == "{":
            depth += 1
        elif ch == "}":
            depth -= 1
            if depth == 0:
                return ioctl_body[start : idx + 1]
    raise AssertionError("unterminated r620 remap block")


HARNESS = r"""
#include <errno.h>
#include <stdbool.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>

typedef uint8_t u8;
typedef uint32_t u32;
#define READ_ONCE(x) (x)
#define NV_RS_KMS_WIRE_ABI_UNSET 0u
#define NV_RS_KMS_WIRE_ABI_R580  1u
#define NV_RS_KMS_WIRE_ABI_R620  2u
#define NV_RS_KMS_CMD_FRAMEBUFFER_CONSOLE_DISABLED 65u

struct fake_file { u8 wire_abi; };
struct fake_params { u32 cmd; };

static long run_remap(bool is_r620, u32 cmd, u32 *out_cmd)
{
    struct fake_file file_obj = { .wire_abi = is_r620 ? NV_RS_KMS_WIRE_ABI_R620 : NV_RS_KMS_WIRE_ABI_R580 };
    struct fake_file *f = &file_obj;
    struct fake_params p = { .cmd = cmd };
    %s
    *out_cmd = p.cmd;
    return 0;
}

int main(void)
{
    u32 out = 0;
    /* R580 mode: every cmd passes through unchanged. */
    for (u32 c = 0; c <= 66u; c++) {
        if (run_remap(false, c, &out) != 0 || out != c) {
            fprintf(stderr, "R580 mismatch for cmd=%%u: out=%%u\n", c, out);
            return 1;
        }
    }
    /* R620 mode: 0..12 unchanged. */
    for (u32 c = 0; c <= 12u; c++) {
        if (run_remap(true, c, &out) != 0 || out != c) {
            fprintf(stderr, "R620 low mismatch for cmd=%%u: out=%%u\n", c, out);
            return 2;
        }
    }
    /* R620 mode: 13..61 shift by +1 to canonical R580 14..62. */
    for (u32 c = 13u; c <= 61u; c++) {
        if (run_remap(true, c, &out) != 0 || out != c + 1u) {
            fprintf(stderr, "R620 shift mismatch for cmd=%%u: out=%%u\n", c, out);
            return 3;
        }
    }
    /* R620 mode: 62 maps to FRAMEBUFFER_CONSOLE_DISABLED (65). */
    if (run_remap(true, 62u, &out) != 0 || out != 65u) {
        fprintf(stderr, "R620 cmd 62 mismatch: out=%%u\n", out);
        return 4;
    }
    /* R620 mode: anything > 62 (63, 64, 65, 66, 0xffffffff) must return -EINVAL. */
    const u32 invalid[] = { 63u, 64u, 65u, 66u, 100u, 0xffffffffu };
    for (size_t i = 0; i < sizeof(invalid) / sizeof(invalid[0]); i++) {
        long rc = run_remap(true, invalid[i], &out);
        if (rc != -EINVAL) {
            fprintf(stderr, "R620 cmd %%u expected -EINVAL, got %%ld (out=%%u)\n",
                    invalid[i], rc, out);
            return 5;
        }
    }
    return 0;
}
"""


class ModesetR620IoctlTests(unittest.TestCase):
    def setUp(self) -> None:
        self.source = strip_c_comments(MODESET_SOURCE.read_text(encoding="utf-8"))

    def test_r620_ioctl_remap_rejects_cmds_above_62(self) -> None:
        compiler = shutil.which("cc")
        if not compiler:
            self.skipTest("requires cc")
        ioctl_body = function_body(self.source, "static long nv_rs_modeset_ioctl(")
        remap_block = extract_r620_remap_block(ioctl_body)
        with tempfile.TemporaryDirectory() as tmp:
            src = Path(tmp) / "remap_test.c"
            exe = Path(tmp) / "remap_test"
            src.write_text(HARNESS % remap_block, encoding="utf-8")
            subprocess.run(
                [compiler, "-std=c11", "-Wall", "-Wextra", "-Werror", str(src), "-o", str(exe)],
                check=True,
            )
            subprocess.run([str(exe)], check=True)

    def test_flip_passes_real_size_to_rust_validators(self) -> None:
        flip_body = function_body(self.source, "static long nv_rs_modeset_flip(")
        self.assertIn("nv_rs_nvkms_validate_flip_620(p->address, p->size,", flip_body)
        self.assertIn("nv_rs_nvkms_validate_flip_580(p->address, p->size,", flip_body)
        self.assertNotIn("valid_size", flip_body)


if __name__ == "__main__":
    unittest.main()
