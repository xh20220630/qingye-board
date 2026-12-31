"""通过真实发行进程检查导出失败后是否有多余的明文文件。"""
import json
import os
from pathlib import Path
import shutil
import subprocess
import tempfile
import unittest

BIN_DIR = os.environ.get("QINGYE_ACTIVITY_BIN_DIR")
PHONE = Path(__file__).parents[1] / "docs/activity/phone.session.json"


@unittest.skipUnless(BIN_DIR, "需要指定包含两个足迹发行程序的目录")
class ActivityExports(unittest.TestCase):
    def setUp(self):
        self.apps = [Path(BIN_DIR).resolve() / f"qingye-{name}.exe" for name in ("activity", "protocol")]
        self.source = "手机 记录.json"

    def fresh_workspace(self):
        temp = tempfile.TemporaryDirectory(prefix="qingye-exports-")
        self.addCleanup(temp.cleanup)
        self.work = Path(temp.name)
        shutil.copyfile(PHONE, self.work / self.source)

    def command(self, app, *args, success=True):
        result = subprocess.run(
            [app, *args], cwd=self.work, capture_output=True, timeout=15,
            env={**os.environ, "LOCALAPPDATA": str(self.work)},
            creationflags=getattr(subprocess, "CREATE_NO_WINDOW", 0),
        )
        self.assertEqual(result.returncode, 0 if success else 1, result.stderr)

    def test_existing_destination_keeps_only_the_owner_and_input(self):
        for app in self.apps:
            with self.subTest(binary=app.name):
                self.fresh_workspace()
                target = self.work / "不能覆盖.md"
                target.write_bytes(b"original")
                self.command(app, "compress", self.source, target.name, success=False)
                self.command(app, "compress", self.source, self.source, success=False)
                self.command(app, "review", "2026-12-28", target.name, self.source, success=False)
                for mode in ("profile", "predict", "dataset"):
                    self.command(app, mode, target.name, self.source, success=False)
                self.assertEqual(target.read_bytes(), b"original")
                self.assertEqual((self.work / self.source).read_bytes(), PHONE.read_bytes())
                self.assertEqual({p.name for p in self.work.iterdir()}, {self.source, target.name})

    def test_both_entry_points_reproduce_the_same_files(self):
        self.fresh_workspace()
        commands = [
            ("摘要.md", ["compress", self.source, "摘要.md"]),
            ("每日回顾.md", ["review", "2026-12-28", "每日回顾.md", self.source]),
            ("画像.json", ["profile", "画像.json", self.source]),
            ("预测.json", ["predict", "预测.json", self.source]),
            ("训练集.jsonl", ["dataset", "训练集.jsonl", self.source]),
        ]
        self.command(self.apps[0], "validate", self.source)
        for name, args in commands:
            target = self.work / name
            with self.subTest(command=args[0]):
                self.command(self.apps[0], *args)
                expected = target.read_bytes()
                target.unlink()
                self.command(self.apps[1], *args)
                self.assertEqual(target.read_bytes(), expected)
                target.unlink()
        self.assertEqual(list(self.work.iterdir()), [self.work / self.source])

    def test_invalid_or_duplicate_input_never_publishes_output(self):
        data = json.loads(PHONE.read_text(encoding="utf-8"))
        data["nodes"][2]["seq"] = 1
        for app in self.apps:
            with self.subTest(binary=app.name):
                self.fresh_workspace()
                invalid = self.work / "错序.json"
                invalid.write_text(json.dumps(data), encoding="utf-8")
                self.command(app, "compress", invalid.name, "无效.md", success=False)
                self.command(app, "dataset", "重复.jsonl", self.source, self.source, success=False)
                self.assertEqual({p.name for p in self.work.iterdir()}, {invalid.name, self.source})


if __name__ == "__main__":
    unittest.main()
