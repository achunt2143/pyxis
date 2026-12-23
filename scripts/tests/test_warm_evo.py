"""warm-evo waits for slow input devices, but never for longer than its limit."""
import os, subprocess, tempfile, threading, time, unittest
from pathlib import Path

SCRIPT = Path(__file__).resolve().parents[2] / "system/libexec/warm-evo"


class WarmEvo(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.tmp = Path(tmp.name)
        (self.tmp / "input").mkdir()

    def run_it(self, limit="4"):
        env = dict(os.environ, PYXIS_INPUTS=str(self.tmp / "input"), PYXIS_LIBS=str(self.tmp),
                   PYXIS_WARM_DIR=str(self.tmp), PYXIS_WARM_LIMIT=limit, PYXIS_WARM_HOLD="1")
        start = time.monotonic()
        code = subprocess.run(["sh", SCRIPT], env=env).returncode
        self.assertEqual(code, 0)
        self.assertEqual(list(self.tmp.glob("warm-evo.*")), [])
        return time.monotonic() - start

    def test_a_slow_device_is_waited_for(self):
        slow = self.tmp / "input/event1"
        os.mkfifo(slow)  # opening it waits for a writer
        (self.tmp / "input/event2").write_text("")
        threading.Timer(0.8, lambda: slow.open("w").close()).start()
        took = self.run_it()
        self.assertGreater(took, 0.7)
        self.assertLess(took, 2.5)

    def test_a_dead_device_costs_only_the_limit(self):
        os.mkfifo(self.tmp / "input/event1")
        self.assertLess(self.run_it("1"), 3)
        os.close(os.open(self.tmp / "input/event1", os.O_RDWR | os.O_NONBLOCK))  # let the opener go

    def test_a_device_that_refuses_is_not_waited_for(self):
        (self.tmp / "input/event1").write_text("")
        (self.tmp / "input/event1").chmod(0)
        self.assertLess(self.run_it(), 2)


if __name__ == "__main__":
    unittest.main()
