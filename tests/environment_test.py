"""离线验证 SSH 采集脚本。仅用模拟文件和进程，不访问真实主机或用户配置。"""
import importlib.util
import sys
import types
import unittest
from pathlib import Path
from unittest.mock import MagicMock, call, patch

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
        with self.assertRaises(ValueError):
            self.edit("if true; then\nexport DEMO=1\nfi\n")
        with self.assertRaises(ValueError):
            self.edit("echo 'multiline\nexport DEMO=1\n'\n")

    def test_complex_shell_is_read_only_for_add_change_and_delete(self):
        for text in ["if true; then\nexport OTHER=2\nfi\n", "f() {\nexport F=1\n}\n",
                     "echo data | \ncat\n", "echo 'multiline\ntext'\n", "export C=$(id)\n",
                     "export PATH=\"$PATH:/opt/bin\"\n", "cat <<EOF\nignored\nEOF\n",
                     "export NAME=x # inline note\n", "export CONT=a\\\nb\n"]:
            for args in [{"value":"updated"}, {"value":None}, {"existing":False, "key":"ADD"}]:
                with self.subTest(text=text, args=args), self.assertRaises(ValueError):
                    self.edit(text + "export DEMO=x\n", **args)
        self.assertTrue(env.literal_file("# notes\nLANG=en\nexport DEMO='safe value'\n"))
        self.assertEqual(self.edit("export DEMO=x\n", value="$(echo text)"), "export DEMO='$(echo text)'\n")

    def test_file_batch_is_atomic_and_reports_partial_failure(self):
        changes = [
            dict(key="DEMO", value=None, existing=True),
            dict(key="EMPTY", value="", existing=False),
            dict(key="NAME", value="a=b c", existing=False),
        ]
        groups = [dict(source="~/.profile", revision="r1", changes=changes),
                  dict(source="~/.bashrc", revision="stale", changes=changes)]
        with patch.object(env, "load", return_value=("# original\nexport DEMO=x\n", "r1", True)), \
                patch.object(env, "replace_file") as save:
            reports = env.apply_files(groups)
            self.assertEqual([r["status"] for r in reports], ["saved", "conflict"])
            self.assertEqual(save.call_count, 1)
            self.assertEqual(save.call_args.args[1], "# original\nexport EMPTY=''\nexport NAME='a=b c'\n")
            self.assertNotIn("a=b c", str(reports))
            save.reset_mock()
            changes[-1]["key"] = "API_TOKEN"
            self.assertEqual(env.apply_files(groups)[0]["status"], "conflict")
            save.assert_not_called()
            changes[-1]["key"] = "EMPTY"
            with self.assertRaises(ValueError):
                env.apply_files(groups)

    def test_host_change_forbids_writes_and_service_actions(self):
        with patch.object(env.sys, "platform", "linux"), patch.object(env, "host_identity", return_value="new"), \
                patch.object(env, "apply_files") as write, patch.object(env, "service_action") as restart, \
                patch("builtins.print") as reply:
            for action in ["apply", "restart", "inspect"]:
                env.main({"action":action, "identity":"old"})
                self.assertIn("error", env.json.loads(reply.call_args.args[0]))
            write.assert_not_called()
            restart.assert_not_called()

    def test_boot_id_only_returns_nonempty_evidence_as_digest(self):
        with patch.object(env, "Path") as path:
            path.return_value.read_text.return_value = " sample\n"
            self.assertEqual(env.boot_fingerprint(), env.hashlib.sha256(b"sample").hexdigest())
            path.return_value.read_text.return_value = " \n"
            self.assertEqual(env.boot_fingerprint(), "")
            path.return_value.read_text.side_effect = PermissionError()
            self.assertEqual(env.boot_fingerprint(), "")

    def test_managed_dropin_never_rewrites_user_files(self):
        path = env.SYSTEM / "api.service.d" / env.MANAGED
        self.assertEqual(env.unit_for(path), "api.service")
        for invalid in [path.with_name("custom.conf"), Path("x.service.d") / env.MANAGED,
                        env.SYSTEM / "-bad.service.d" / env.MANAGED]:
            with self.assertRaises(ValueError):
                env.unit_for(invalid)
        group = dict(source=str(path), revision="s",
                     changes=[dict(key="NAME", value="demo=a b", existing=False)])
        with patch.object(env, "managed_target", return_value=("api.service", None, "s", None, {})), \
                patch.object(env.os.path, "lexists", return_value=True), \
                patch.object(env, "replace_file") as save, patch.object(env, "systemctl") as manager:
            self.assertEqual(env.apply_files([group])[0]["status"], "saved")
            save.assert_called_once_with(path, env.HEADER + 'Environment="NAME=demo=a b"\n', None)
            manager.assert_not_called()
            for text in ["[Service]\n", env.HEADER + "ExecStart=bad\n",
                         env.HEADER + 'Environment="NAME=%i"\n']:
                with self.assertRaises(ValueError):
                    env.managed_values(text)

    def test_restart_is_separate_and_bound_to_reviewed_process(self):
        path = env.SYSTEM / "api.service.d" / env.MANAGED
        req = dict(action="inspect", source=str(path), revision="s", keys=["NAME"])
        target = ("api.service", "/etc/systemd/system/api.service", "s", "r", {"NAME": "value"})
        with patch.object(env, "managed_target", return_value=target), \
                patch.object(env, "service_pid", return_value=42) as pid, \
                patch.object(env, "identity", return_value="100") as tick, \
                patch.object(env, "systemctl") as manager, \
                patch.object(env, "check_process", return_value={"NAME": True}) as check:
            req.update(env.service_action(req))
            manager.assert_not_called()
            req["action"] = "restart"
            tick.return_value = "101"
            with self.assertRaises(ValueError):
                env.service_action(req)
            manager.assert_not_called()
            tick.return_value = "100"
            self.assertNotIn("checks", env.service_action(req))
            check.assert_not_called()
            manager.reset_mock()
            pid.side_effect = [42, 42, 43, 43]
            report = env.service_action(req)
            self.assertEqual(report["new_pid"], 43)
            self.assertEqual(report["checks"], {"NAME": True})
            self.assertNotIn("value", str(report))
            self.assertEqual(manager.call_args_list, [call("daemon-reload"), call("try-restart", "--", "api.service")])

    def test_verification_reports_only_match_results(self):
        with patch.object(env, "Path") as path, patch.object(env, "identity", return_value="9"):
            stream = (path.return_value / "43" / "environ").open.return_value.__enter__.return_value
            stream.read.return_value = b"DEMO=a=b\0EMPTY=\0SECRET=private\0"
            self.assertEqual(env.check_process(43, "9", {"DEMO": "a=b", "EMPTY": "", "MISSING": None,
                                                          "OTHER": "x"}),
                             {"DEMO": True, "EMPTY": True, "MISSING": True, "OTHER": False})
            with self.assertRaises(ValueError):
                env.check_process(43, "10", {"DEMO": "a=b"})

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
        with patch.dict(sys.modules, {"pwd": pwd}), patch.object(env, "process_context", return_value={}):
            result = env.process(path, {"DEMO": "a=b", "LANG": "zh"})
            self.assertEqual(result["start"], "300")
            self.assertEqual(result["links"], {"DEMO": "同值", "LANG": "异值", "API_TOKEN": "未比较"})
            self.assertNotIn("hidden", str(result))
            with patch.object(env, "identity", side_effect=["1", "2"]), self.assertRaises(FileNotFoundError):
                env.process(path, {})
            stream.read.side_effect = PermissionError()
            self.assertIsNone(env.process(path, {})["links"])

    def test_cgroup_and_namespace_evidence_is_limited(self):
        from io import BytesIO
        digest = "a0" * 32
        raw = "0::/system.slice/api.service/docker-" + digest + ".scope\n"
        path = MagicMock()
        files = {k: MagicMock() for k in ("cgroup", "status", "ns")}
        path.__truediv__.side_effect = files.get
        files["cgroup"].open.return_value = BytesIO(raw.encode())
        files["status"].open.return_value = BytesIO(b"Name:\tapp\nNSpid:\t2468\t37\t1\n")
        (files["ns"] / "pid").stat.return_value.st_ino = 1270
        context = env.process_context(path)
        self.assertEqual(context, {"service":"api.service", "container":"Docker " + digest[:12],
                                   "namespace":1270, "pids":[2468, 37, 1]})
        self.assertEqual(env.cgroup_labels("0::/foo/" + digest), {})
        self.assertEqual(env.cgroup_labels("1:cpu:/docker/" + digest), {"container":"Docker " + digest[:12]})
        self.assertEqual(env.cgroup_labels("0::/cri-containerd-" + digest + ".scope"),
                         {"container":"containerd " + digest[:12]})
        self.assertNotIn("container", env.cgroup_labels(raw + "1:cpu:/docker/" + "b"*64))
        files["cgroup"].open.side_effect = PermissionError()
        files["status"].open.return_value = BytesIO(b"NSpid:\t2468\n")
        self.assertEqual(env.process_context(path), {"namespace":1270, "pids":[2468]})
        files["status"].open.side_effect = FileNotFoundError()
        self.assertEqual(env.process_context(path), {"namespace":1270})


if __name__ == "__main__":
    unittest.main()
