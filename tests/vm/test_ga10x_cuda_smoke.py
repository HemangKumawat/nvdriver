"""Check the first GA10x smoke verdict with CPU-only CUDA replies."""

import contextlib
import ctypes
import io
from pathlib import Path
import queue
import sys
import threading
import unittest
from unittest.mock import patch

ROOT = Path(__file__).resolve().parents[2]
if str(ROOT) not in sys.path:
    sys.path.insert(0, str(ROOT))

from tools.vm import ga10x_cuda_smoke as smoke


class StopAfterVector(Exception):
    pass


class VectorCuda:
    def __init__(self, corrupt=None, elapsed=0.25):
        self.inputs = []
        self.corrupt = corrupt
        self.elapsed = elapsed

    def __getattr__(self, name):
        if name.startswith("cu"):
            return lambda *args: 0
        raise AttributeError(name)

    def cuMemAlloc_v2(self, address, size):
        if size == 4:  # The atomic test starts here.
            raise StopAfterVector
        return 0

    def cuMemcpyHtoDAsync_v2(self, device, host, size, stream):
        self.inputs.append(host)
        return 0

    def cuMemcpyDtoHAsync_v2(self, host, device, size, stream):
        a, b = self.inputs
        for i in range(len(host)):
            host[i] = a[i] + b[i]
        if self.corrupt is not None:
            index, value = self.corrupt
            host[index] = value
        return 0

    def cuEventElapsedTime(self, output, start, end):
        ctypes.cast(output, ctypes.POINTER(ctypes.c_float))[0] = self.elapsed
        return 0


class VectorSmokeTests(unittest.TestCase):
    def run_vector(self, **kwargs):
        output = io.StringIO()
        with patch.object(smoke, "load_cuda", return_value=VectorCuda(**kwargs)), contextlib.redirect_stdout(output):
            try:
                smoke.main()
            except StopAfterVector:
                return output.getvalue()

    def test_correct_readback_reaches_atomic_test(self):
        self.assertIn("VEC_ADD_D2D_EVENT: OK elapsed_ms=0.250", self.run_vector())
        self.assertIn("VEC_ADD_D2D_EVENT: OK elapsed_ms=0.000", self.run_vector(elapsed=0.0))

    def test_corruption_at_vector_endpoints_and_interior(self):
        for index, value in ((0, -1), (8192, float("nan")), (32768, -1), (65534, float("inf")), (65535, -1)):
            with self.subTest(index=index), self.assertRaisesRegex(RuntimeError, f"vec_add mismatch at {index}:"):
                self.run_vector(corrupt=(index, value))

    def test_invalid_event_time(self):
        for elapsed in (-1.0, float("inf"), float("nan")):
            with self.subTest(elapsed=elapsed), self.assertRaisesRegex(RuntimeError, "elapsed"):
                self.run_vector(elapsed=elapsed)


class ConcurrentSmokeTests(unittest.TestCase):
    def test_both_contexts_live_through_both_submissions(self):
        # A ready kernel on the first worker must not be enough. Delay the
        # second worker at both setup and submission to test both joins.
        calls = queue.Queue()
        answers = queue.Queue()
        permit_setup = threading.Event()
        permit_launch = threading.Event()
        gate = threading.Barrier(2, timeout=5)

        class WorkerCuda(VectorCuda):
            def cuMemAlloc_v2(self, *args):
                return 0

            def cuMemcpyHtoD_v2(self, *args):
                if threading.current_thread().name == "second":
                    if not permit_setup.wait(5):
                        raise TimeoutError("setup")
                else:
                    calls.put("ready")
                return 0

            def cuLaunchKernel(self, *args):
                if threading.current_thread().name == "second":
                    if not permit_launch.wait(5):
                        raise TimeoutError("launch")
                else:
                    calls.put("launched")
                return 0

            def cuMemcpyDtoH_v2(self, dest, *args):
                ctypes.cast(dest, ctypes.POINTER(ctypes.c_uint32))[0] = 4096
                return 0

            def cuCtxDestroy_v2(self, ctx):
                calls.put("destroy")
                return 0

        threads = [threading.Thread(name=name, target=smoke._worker, args=(i, answers, gate))
                   for i, name in enumerate(("first", "second"), 1)]
        with patch.object(smoke, "load_cuda", return_value=WorkerCuda()):
            try:
                for t in threads:
                    t.start()
                self.assertEqual(calls.get(timeout=5), "ready")
                with self.assertRaises(queue.Empty):
                    calls.get(timeout=0.1)
                permit_setup.set()
                self.assertEqual(calls.get(timeout=5), "launched")
                with self.assertRaises(queue.Empty):
                    calls.get(timeout=0.1)
            finally:
                permit_setup.set()
                permit_launch.set()
                for t in threads:
                    t.join(6)
                    self.assertFalse(t.is_alive())
        self.assertEqual(sorted(answers.get_nowait() for _ in threads), [(1, "OK"), (2, "OK")])
        self.assertEqual([calls.get_nowait() for _ in threads], ["destroy", "destroy"])

    def test_setup_failure_breaks_the_other_workers_wait(self):
        replies = queue.Queue()
        gate = threading.Barrier(2, timeout=5)
        with patch.object(smoke, "load_cuda") as lib:
            lib.return_value.cuInit.return_value = 101
            smoke._worker(1, replies, gate)
            self.assertTrue(gate.broken)
            self.assertEqual(replies.get_nowait(), (1, "ERR:cuInit failed with CUresult=101"))


class SmokeTraceTests(unittest.TestCase):
    def test_default_is_silent_and_preserves_library(self):
        with patch.dict(smoke.os.environ, {"GA10X_SMOKE_TRACE": "0"}), \
             patch.object(smoke.ctypes, "CDLL") as lib, patch.object(smoke.os, "write") as write:
            self.assertIs(smoke.load_cuda(), lib.return_value)
            smoke._trace("parent cleanup")
            write.assert_not_called()

    def test_worker_records_failing_call_before_reporting_error(self):
        from queue import Queue
        replies = Queue()
        with patch.dict(smoke.os.environ, {"GA10X_SMOKE_TRACE": "1"}), \
             patch.object(smoke.ctypes, "CDLL") as lib, patch.object(smoke.os, "write") as write:
            lib.return_value.cuInit.return_value = 101
            smoke._worker(2, replies)
            self.assertEqual(replies.get_nowait(), (2, "ERR:cuInit failed with CUresult=101"))
            lib.return_value.cuInit.assert_called_once_with(0)
            events = []
            for call in write.call_args_list:
                fd, line = call.args
                self.assertEqual(fd, 2)
                prefix, event = line.decode().split(f" pid={smoke.os.getpid()} ")
                self.assertRegex(prefix, r"^GA10X_TRACE ns=\d+$")
                events.append(event)
            self.assertEqual(events, ["worker=2 begin\n", "enter cuInit\n",
                                      "leave cuInit rc=101\n", "worker=2 error\n"])

    def test_closed_trace_sink_does_not_prevent_teardown(self):
        with patch.dict(smoke.os.environ, {"GA10X_SMOKE_TRACE": "1"}), \
             patch.object(smoke.ctypes, "CDLL") as lib, patch.object(smoke.os, "write", side_effect=BrokenPipeError):
            lib.return_value.cuCtxDestroy_v2.return_value = 201
            self.assertEqual(smoke.load_cuda().cuCtxDestroy_v2(None), 201)
            lib.return_value.cuCtxDestroy_v2.assert_called_once_with(None)

    def test_interrupted_teardown_has_no_return_marker(self):
        with patch.dict(smoke.os.environ, {"GA10X_SMOKE_TRACE": "1"}), \
             patch.object(smoke.ctypes, "CDLL") as lib, patch.object(smoke.os, "write") as write:
            lib.return_value.cuCtxDestroy_v2.side_effect = InterruptedError
            with self.assertRaises(InterruptedError):
                smoke.load_cuda().cuCtxDestroy_v2(None)
            write.assert_called_once()
            self.assertTrue(write.call_args.args[1].endswith(b" enter cuCtxDestroy_v2\n"))


if __name__ == "__main__":
    unittest.main()
