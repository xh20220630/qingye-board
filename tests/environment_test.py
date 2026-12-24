"""离线验证 SSH 采集脚本。仅用模拟文件和进程，不访问真实主机或用户配置。"""
import importlib.util
import sys
import types
import unittest
from pathlib import Path
from unittest.mock import MagicMock, patch

spec = importlib.util.spec_from_file_location("env", Path(__file__).parents[1] / "src/remote/environment.py")
env = importlib.util.module_from_spec(spec)
spec.loader.exec_module(env)


class Environment(unittest.TestCase):
    def test_literals(self):
        self.assertEqual(env.parse("export EMPTY="), ("EMPTY", ""))
        self.assertEqual(env.parse("export DEMO='a=b c'"), ("DEMO", "a=b c"))
        self.assertEqual(env.parse('export PATH="$PATH:/opt/bin"'), ("PATH", None))
        self.assertEqual(env.parse("export NAME=$(whoami)"), ("NAME", None))
        self.assertEqual(env.parse("LANG=en_US.UTF-8", True), ("LANG", "en_US.UTF-8"))
        self.assertFalse(env.visible("API_TOKEN", "x"))
        self.assertFalse(env.visible("DB", "postgres://a:b@example"))
        self.assertTrue(env.visible("EMPTY", ""))

    def edit(self, source, **fields):
        # 截获写入，只验证最终内容和版本，Windows 上也可运行。
        req = dict(key="DEMO", source="~/.profile", value="a b", existing=True, revision="r1")
        req.update(fields)
        with patch.object(env, "load", return_value=(source, "r1", True)), patch.object(env, "replace_file") as save:
            env.change(req)
            return save.call_args.args[1]

    def test_edit(self):
        self.assertEqual(self.edit("# text\nexport DEMO=x\n"), "# text\nexport DEMO='a b'\n")
        self.assertEqual(self.edit("export DEMO=x\n", value=None), "")
        self.assertEqual(self.edit("# text\n", existing=False, value=""), "# text\nexport DEMO=''\n")
        with self.assertRaises(ValueError):
            self.edit("export DEMO=1\n", revision="old")
        with self.assertRaises(ValueError):
            self.edit("export DEMO=1\nexport DEMO=2\n")
        with self.assertRaises(ValueError):
            self.edit("export DEMO=$HOME\n")
        with self.assertRaises(ValueError):
            self.edit("export DEMO=1\n", value="a\nb")

    def test_unit_declarations(self):
        # 不读取宿主机服务，确认仅提取 Service 段且屏蔽密钥与动态值。
        directory, path = MagicMock(), MagicMock()
        directory.glob.side_effect = [[path], []]
        path.parent.is_symlink.return_value = False
        text = ('[Unit]\nEnvironment=SKIP=1\n[Service]\n'
                'Environment="DEMO=a b" API_TOKEN=hidden\nEnvironment=DYNAMIC=%i\n')
        with patch.object(env, "load", return_value=(text, "rev", False)):
            rows = list(env.service_definitions(directory))
        self.assertEqual([(row["key"], row["value"]) for row in rows],
                         [("DEMO", "a b"), ("API_TOKEN", None)])

    def test_process(self):
        # 进程名含右括号，值可以包含等号。同一个 PID 启动时钟变化时放弃结果。
        path = MagicMock()
        path.name = "42"
        files = {k: MagicMock() for k in ["stat", "comm", "environ"]}
        path.__truediv__.side_effect = files.get
        files["stat"].read_bytes.return_value = b"42 (a) b) S " + b"0 " * 18 + b"300 0"
        files["comm"].read_bytes.return_value = b"demo\n"
        stream = files["environ"].open.return_value.__enter__.return_value
        stream.read.return_value = b"DEMO=a=b\0LANG=en\0API_TOKEN=hidden\0"
        pwd = types.SimpleNamespace(getpwuid=lambda uid: types.SimpleNamespace(pw_name="test"))
        with patch.dict(sys.modules, {"pwd": pwd}):
            result = env.process(path, {"DEMO": "a=b", "LANG": "zh"})
            self.assertEqual(result["start"], "300")
            self.assertEqual(result["links"], {"DEMO": "同值", "LANG": "异值", "API_TOKEN": "未比较"})
            self.assertNotIn("hidden", str(result))
            with patch.object(env, "identity", side_effect=["1", "2"]), self.assertRaises(FileNotFoundError):
                env.process(path, {})
            stream.read.side_effect = PermissionError()
            self.assertIsNone(env.process(path, {})["links"])


if __name__ == "__main__":
    unittest.main()
