"""system/libexec/pyxis-health-check against a fake Echo and a fake uptime."""
import json, os, subprocess, tempfile, unittest
from pathlib import Path

SCRIPT = Path(__file__).resolve().parents[2] / "system/libexec/pyxis-health-check"


class HealthCheck(unittest.TestCase):
    def setUp(self):
        self.dir = Path(self.enterContext(tempfile.TemporaryDirectory()))
        (self.dir / "os").write_text('VERSION_ID="9.9"\n')
        (self.dir / "uptime").write_text("10.5 3.0\n")

    def check(self, cli):
        exe = self.dir / "cli"
        exe.write_text("#!/bin/bash\n" + cli)
        exe.chmod(0o755)
        env = dict(os.environ, ECHO_CLI=str(exe), PYXIS_HEALTH_DIR=str(self.dir / "health"),
                   PYXIS_FIRST_PAINT_FILE=str(self.dir / "painted"), PYXIS_OS_RELEASE=str(self.dir / "os"),
                   PYXIS_UPTIME_FILE=str(self.dir / "uptime"), PYXIS_HEALTH_NO_REBOOT="1")
        return subprocess.run(["bash", str(SCRIPT)], env=env, capture_output=True, text=True, timeout=20)

    def test_a_healthy_boot_passes(self):
        (self.dir / "painted").touch()
        r = self.check('[ "$1" = ping ] || echo \'{"destination":"org.pyxis.evo","reachable":true}\'')
        self.assertEqual(r.returncode, 0, r.stdout)

    def test_time_is_the_uptime(self):
        # Two minutes of uptime pass between looks: that is the limit, though
        # hardly a second went by on the wall.
        r = self.check(f'echo "131.0 3.0" > {self.dir}/uptime; exit 1')
        self.assertEqual(r.returncode, 1)
        said = json.loads((self.dir / "health/9.9.json").read_text())
        self.assertEqual(said["failed"], ["echo", "evo", "shell"])
        self.assertIn("after 121 s", said["detail"])

    def test_nothing_reads_the_wall_clock_to_wait(self):
        code = [l for l in SCRIPT.read_text().splitlines() if not l.lstrip().startswith("#")]
        self.assertFalse([l for l in code if "SECONDS" in l])


if __name__ == "__main__":
    unittest.main()
