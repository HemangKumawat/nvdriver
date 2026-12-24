"""Static guard: the native modeset ioctls copy from and to user memory before they take a KMS reference.

The GPU's removal waits for every reference of the KMS device. A user copy made while one is held can wait on a
page fault that never resolves, and the removal then waits with it. The ioctls that copy something besides
their request header (the EDID override of the dynamic display query, the zero reply of NOTIFY_VBLANK, the
per-head header of FLIP, and the ENABLE_VBLANK_SEM_CONTROL handle) must therefore do that copy before
nv_rs_modeset_get_device_info() or kms_dev_get(), or after they dropped the reference. ENABLE also drops
nv_rs_modeset_owner_lock and f->lock around that copy.
"""

from pathlib import Path
import re
import unittest

ROOT = Path(__file__).resolve().parents[2]
MODESET_SOURCE = ROOT / "kernel-open/nvidia-modeset/nvidia_rs_modeset.c"


def function_body(source: str, signature: str) -> str:
    start = source.index(signature)
    return source[start : source.index("\n}\n", start) + 3]


def strip_c_comments(source: str) -> str:
    """Drops /* */ and // comments (the checks look at code only); string literals here hold no comment markers."""
    return re.sub(r"/\*.*?\*/|//[^\n]*", "", source, flags=re.S)


class UserCopyBeforeKmsRefTests(unittest.TestCase):
    def setUp(self) -> None:
        self.source = strip_c_comments(MODESET_SOURCE.read_text(encoding="utf-8"))

    def test_notify_vblank_writes_its_reply_before_the_reference(self) -> None:
        body = function_body(self.source, "static long nv_rs_modeset_notify_vblank(")
        reply = body.index("copy_to_user((u8 __user *)(uintptr_t)p->address + 16u, &zero")
        self.assertLess(reply, body.index("nv_rs_modeset_get_device_info("))
        # the waiter is published only after the reply was written
        self.assertLess(reply, body.index("list_add_tail(&waiter->link"))
        self.assertEqual(body.count("copy_to_user("), 1)

    def test_flip_reads_the_head_header_before_the_reference(self) -> None:
        body = function_body(self.source, "static long nv_rs_modeset_flip(")
        get_info = body.index("nv_rs_modeset_get_device_info(")
        header_580 = body.index("copy_from_user(fh_hdr,")
        header_620 = body.index("copy_from_user(&fh_heads_620[i],")
        self.assertLess(header_580, get_info)
        self.assertLess(header_620, get_info)
        # Any reply clear_user must happen only after the KMS reference is dropped.
        reply_clear = body.index("clear_user(")
        last_close = body.rindex("kms_close_device(kms_dev);")
        self.assertGreater(reply_clear, last_close)
        self.assertEqual(body.count("copy_to_user("), 0)

    def test_enable_vblank_sem_copies_the_handle_outside_the_modeset_locks(self) -> None:
        body = function_body(self.source, "static long nv_rs_modeset_enable_vblank_sem_control(")
        copy = body.index("copy_to_user((u8 __user *)(uintptr_t)p->address + 24u, &handle")
        drop_file = body.rindex("mutex_unlock(&f->lock);", 0, copy)
        drop_owner = body.rindex("mutex_unlock(&nv_rs_modeset_owner_lock);", 0, copy)
        get_info = body.index("nv_rs_modeset_get_device_info(")
        relock_owner = body.index("mutex_lock(&nv_rs_modeset_owner_lock);", get_info)
        relock_file = body.index("mutex_lock(&f->lock);", get_info)
        publish = body.index("list_add(&s->dev_link")
        self.assertLess(drop_file, copy)
        self.assertLess(drop_owner, copy)
        self.assertLess(copy, get_info)
        self.assertLess(get_info, relock_owner)
        self.assertLess(relock_owner, relock_file)
        self.assertLess(relock_file, publish)
        self.assertEqual(body.count("copy_to_user("), 1)
        self.assertEqual(body.count("kms_dev_get("), 0)

    def test_dynamic_query_drops_the_reference_before_the_edid_override(self) -> None:
        body = function_body(self.source, "static long nv_rs_modeset_query_dpy_dynamic_data(")
        get = body.index("kms_dev_get(")
        override = body.index("(const u8 __user *)(uintptr_t)p->address + 22u")
        drop = body.index("if (kms_dev && (!connected || ignore_edid || override_edid)) {")
        self.assertLess(get, drop)
        # the guarded block does exactly this, unconditionally: release the reference, then forget it; and it ends
        # before the override copy
        open_brace = body.index("{", drop)
        block_end = body.index("\n\t}\n", drop)
        statements = " ".join(body[open_brace + 1 : block_end].split())
        self.assertEqual(statements, "kms_close_device(kms_dev); kms_dev = NULL;")
        self.assertLess(block_end, override)


if __name__ == "__main__":
    unittest.main()
