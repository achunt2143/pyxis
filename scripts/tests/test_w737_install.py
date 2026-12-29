"""What the tablet's installer (mkosi/w737/install/w737-install) may replace, and what
it counts as trouble. The whole of it runs in scripts/serial-tests/w737-install."""
import subprocess
import tempfile
import unittest
from pathlib import Path

SCRIPT = Path(__file__).resolve().parents[2] / "mkosi/w737/install/w737-install"
ROOT_ID = "0a1b2c3d-0000-4000-8000-00000000abcd"
ROOT_TYPE = "B921B045-1DF0-41C3-AF44-4C6F280D3FAE"
HEAD = "label: gpt\nlabel-id: 11111111-2222-3333-4444-555555555555\ndevice: /dev/sdb\nunit: sectors\nfirst-lba: 6\nlast-lba: 31248378\nsector-size: 4096\n\n"
# The tablet's own (stage 1's notes), the third its Windows.
WINDOWS = HEAD + """\
/dev/sdb1 : start=         256, size=       66560, type=C12A7328-F81F-11D2-BA4B-00A0C93EC93B, uuid=AAAAAAAA-0000-4000-8000-000000000001, name="EFI system partition", attrs="GUID:63"
/dev/sdb2 : start=       66816, size=       32768, type=E3C9E316-0B5C-4DB8-817D-F92DF00215AE, uuid=AAAAAAAA-0000-4000-8000-000000000002, name="Microsoft reserved partition", attrs="GUID:63"
/dev/sdb3 : start=       99584, size=    29176576, type=EBD0A0A2-B9E5-4433-87C0-68B6B72699C7, uuid=AAAAAAAA-0000-4000-8000-000000000003, name="Basic data partition"
/dev/sdb4 : start=    29276160, size=      174848, type=DE94BBA4-06D1-4D40-A16A-BFD50179D6AC, uuid=AAAAAAAA-0000-4000-8000-000000000004, attrs="RequiredPartition GUID:63"
/dev/sdb5 : start=    29451008, size=     1703936, type=EBD0A0A2-B9E5-4433-87C0-68B6B72699C7, uuid=AAAAAAAA-0000-4000-8000-000000000005, name="Basic data partition"
"""


def lib(command, text=""):
    out = subprocess.run(["bash", "-c", f'PYXIS_INSTALL_LIB=1 PYXIS_INSTALL_LOG=/dev/null; . "{SCRIPT}"; {command}'],
                         input=text, capture_output=True, text=True)
    return out.stdout.strip()


def parts(table):
    return {line.split(" :")[0].removeprefix("/dev/sdb"): line for line in table.splitlines() if line.startswith("/dev/")}


class Installer(unittest.TestCase):
    def new(self, old, region):
        with tempfile.TemporaryDirectory() as tmp:
            table = Path(tmp) / "table"
            table.write_text(old)
            numbers = lib(f'new_table /dev/sdb {table} {region.replace(" windows", "").replace(" pyxis", "")} '
                          f'{ROOT_ID} pyxis_9 {ROOT_TYPE}; echo "${{new[*]}}"')
            return numbers, (Path(tmp) / "table.new").read_text()

    def test_windows_alone_is_replaced(self):
        region = lib("region", WINDOWS)
        self.assertEqual(region, "99584 29276160 windows 3")
        numbers, table = self.new(WINDOWS, region)
        self.assertEqual(numbers, "3 6 7")
        old, new = parts(WINDOWS), parts(table)
        self.assertEqual(sorted(new), ["1", "2", "3", "4", "5", "6", "7"])
        for kept in "245":
            self.assertEqual(new[kept], old[kept])
        self.assertEqual(new["1"], old["1"].replace("EFI system partition", "PYXIS-ESP"))
        self.assertTrue(table.startswith(HEAD))
        self.assertIn(f'start=99584, size=786432, type={ROOT_TYPE}, uuid={ROOT_ID}, name="pyxis_9"', new["3"])
        self.assertIn("start=886016", new["6"])
        self.assertIn('start=1672448, size=27603712', new["7"])
        self.assertIn('name="pyxis-data"', new["7"])

    def test_pyxis_is_replaced_where_it_is(self):
        _, table = self.new(WINDOWS, lib("region", WINDOWS))
        region = lib("region", table)
        self.assertEqual(region, "99584 29276160 pyxis 3,6,7")
        numbers, again = self.new(table, region)
        self.assertEqual(numbers, "3 6 7")
        for n in "12457":
            self.assertEqual(parts(again)[n], parts(table)[n])

    def test_anything_else_is_left_alone(self):
        lines = WINDOWS.splitlines(keepends=True)
        _, pyxis = self.new(WINDOWS, lib("region", WINDOWS))
        for what, table in {
            "no Windows": "".join(l for l in lines if not l.startswith("/dev/sdb3")),
            "two of its size": WINDOWS + lines[10].replace("sdb3", "sdb6").replace("99584", "40000000"),
            "a small one": WINDOWS.replace("29176576", "2917657"),
            "nothing": HEAD, "no table": "",
            "Pyxis and Windows": pyxis + lines[10].replace("sdb3", "sdb8").replace("99584", "40000000"),
            "a stranger in between": pyxis + '/dev/sdb8 : start= 1000000, size= 1000, type=X, name="mine"\n',
            "half of Pyxis": "".join(l for l in pyxis.splitlines(keepends=True) if "_empty" not in l),
        }.items():
            with self.subTest(what):
                self.assertEqual(lib("region", table), "")

    def test_values(self):
        with tempfile.NamedTemporaryFile("w") as f:
            f.write(WINDOWS)
            f.flush()
            get = lambda n, key: lib(f"value {f.name} /dev/sdb {n} {key}")
            self.assertEqual(get(1, "type"), "c12a7328-f81f-11d2-ba4b-00a0c93ec93b")
            self.assertEqual(get(3, "uuid"), "aaaaaaaa-0000-4000-8000-000000000003")
            self.assertEqual(get(5, "name"), "basic data partition")
            self.assertEqual(get(4, "name"), "")

    def test_only_the_tablets_kind_of_storage(self):
        with tempfile.TemporaryDirectory() as tmp:
            base = Path(tmp)
            (base / "class/block").mkdir(parents=True)
            for name, driver, lun in (("sda", "usb-storage", 0), ("sdb", "ufshcd", 0), ("sdc", "ufshcd", 5), ("sdd", "ahci", 0)):
                host = base / f"devices/{name}/host3"
                device = host / f"target3:0:0/3:0:0:{lun}"
                (host / "scsi_host/host3").mkdir(parents=True)
                (host / "scsi_host/host3/proc_name").write_text(driver + "\n")
                (device / "block" / name / (name + "1")).mkdir(parents=True)
                (device / "block" / name / (name + "1") / "partition").write_text("1\n")
                (device / "block" / name / "device").symlink_to(device)
                (base / "class/block" / name).symlink_to(device / "block" / name)
                (base / "class/block" / (name + "1")).symlink_to(device / "block" / name / (name + "1"))
            self.assertEqual(lib(f"sys={tmp}; inside_disks"), "sdb 0\nsdc 5")

    def errors(self, text):
        return int(lib("dmesg() { cat; }; storage_errors", text))

    def test_what_went_wrong_in_stage_1_is_trouble(self):
        self.assertEqual(self.errors(
            "ufshcd-qcom 1d84000.ufshc: ufshcd_err_handler started; HBA state eh_non_fatal; saved_err = 4\n"
            "devfreq 1d84000.ufshc: dvfs failed with (-16) error\n"
            "I/O error, dev sdb, sector 2048 op 0x0:(READ)\n"
            "critical medium error, dev sdb, sector 1 op 0x0:(READ)\n"), 4)

    def stopped(self, words, dmesg):
        return lib(f'words=" {words} "; dmesg() {{ echo "{dmesg}"; }}; finish() {{ echo "FINISH $1"; }}; '
                   'next_start() { echo "NEXT $1"; }; stop "it broke" < /dev/null')

    def test_after_an_error_the_next_start_is_slower(self):
        failing = "ufshcd-qcom 1d84000.ufshc: ufshcd_err_handler started; saved_err = 4"
        out = self.stopped("pyxis.try=1", failing)
        menu = (SCRIPT.parent / "grub.cfg").read_text()
        self.assertRegex(menu, r"start 4 1 tablet-slow.dtb initrd-install .*pyxis.storage=slow")
        self.assertIn("NEXT 4", out)
        self.assertIn("Nothing on the tablet was changed.", out)
        self.assertIn("FINISH poweroff", out)
        self.assertNotIn("NEXT", self.stopped("pyxis.try=4 pyxis.storage=slow", failing))
        self.assertNotIn("NEXT", self.stopped("pyxis.try=1", "scsi host0: ufshcd"))

    def test_an_ordinary_start_is_not(self):
        self.assertEqual(self.errors(
            "ufshcd-qcom 1d84000.ufshc: freq-table-hz property not specified\n"
            "ufshcd-qcom 1d84000.ufshc: power saving is off\n"
            "scsi host0: ufshcd\n"
            "scsi 0:0:0:49488: Well-known LUN    SAMSUNG  KLUDG4U1EA-B0C1\n"
            "sd 0:0:0:0: [sdb] Attached SCSI disk\n"), 0)


if __name__ == "__main__":
    unittest.main()
