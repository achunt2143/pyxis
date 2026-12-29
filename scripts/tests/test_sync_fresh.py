"""mkosi.sync refuses a shell or app build that is older than its sources."""
import os
import re
import subprocess
import tempfile
import unittest
from pathlib import Path

SYNC = Path(__file__).resolve().parents[2] / "mkosi" / "mkosi.sync"


class FreshBuild(unittest.TestCase):
    def setUp(self):
        body = re.search(r"^fresh_build\(\) \{.*?^\}", SYNC.read_text(), re.S | re.M)
        self.assertIsNotNone(body)
        self.function = body.group(0)
        self.tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self.tmp.cleanup)
        self.exp = Path(self.tmp.name) / "a folder"
        for f in ("dist/index.html", "dist/assets/main.js", "src/App.tsx", "src/__tests__/a.ts",
                  "src/b.test.ts", "packages/app-sdk/src/words.ts", "package-lock.json"):
            self.touch(f, 1000)
        self.touch("dist/assets/main.js", 2000)

    def touch(self, name, when):
        f = self.exp / name
        f.parent.mkdir(parents=True, exist_ok=True)
        f.write_text("x")
        os.utime(f, (when, when))

    def check(self):
        script = f'''set -euo pipefail
log() {{ echo "$*"; }}
exp="{self.exp}"
{self.function}
fresh_build "$exp/dist" "$exp/src"
echo went on'''
        return subprocess.run(["bash", "-c", script], capture_output=True, text=True)

    def test_a_current_build_goes_in(self):
        r = self.check()
        self.assertEqual((r.returncode, r.stdout), (0, "went on\n"), r.stderr)

    def test_an_older_build_stops_the_image(self):
        for changed in ("src/App.tsx", "packages/app-sdk/src/words.ts", "package-lock.json"):
            self.touch(changed, 3000)
            r = self.check()
            self.assertEqual(r.returncode, 1, changed)
            self.assertIn(changed, r.stdout)
            self.assertIn("make pyxis-build", r.stdout)
            self.touch(changed, 1000)

    def test_a_changed_test_does_not_matter(self):
        self.touch("src/__tests__/a.ts", 3000)
        self.touch("src/b.test.ts", 3000)
        self.assertEqual(self.check().returncode, 0)

    def test_both_the_shell_and_the_apps_are_checked(self):
        self.assertEqual(len(re.findall(r"^ +fresh_build ", SYNC.read_text(), re.M)), 2)


if __name__ == "__main__":
    unittest.main()
