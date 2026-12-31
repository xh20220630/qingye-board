"""离线模拟 SSH 端的 procfs、命令和进程句柄，不连接主机或操作真实服务。"""
import importlib.util
import io
import json
import tempfile
import unittest
from contextlib import redirect_stdout
from pathlib import Path
from unittest.mock import MagicMock, patch

SPEC = importlib.util.spec_from_file_location("projects", Path(__file__).parents[1] / "src/remote/projects.py")
projects = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(projects)


class TcpProjects(unittest.TestCase):
    def setUp(self):
        self.rules = dict(web=[["vite", "Vite"], ["next", "Next"]], api=["fastify"],
                          dev=["npm run"], background=["/.vscode-server/"])
        self.row = dict(ip="0.0.0.0", port=80, pid=42, birth=200, name="demo", can_stop=True)
        self.data = dict(identity="boot/1000/net", listeners=[self.row])
        self.stop = dict(ports=[80], pid=42, identity=self.data["identity"], expected=[[80, 42, 200]],
                         command="", directory="")

    def test_only_listeners_and_no_missing_permission_as_stopped(self):
        with tempfile.TemporaryDirectory() as folder, patch.object(projects, "PROC", Path(folder)):
            (projects.PROC / "net").mkdir()
            (projects.PROC / "net/tcp").write_text(
                "header\n0: 0100007F:0050 x 0A x x x x x 91\n1: 00000000:1F90 x 01 x x x x x 92\n")
            self.assertEqual(projects.sockets(), [("127.0.0.1", 80, "91")])
            (projects.PROC / "net/tcp6").write_text(
                "header\n0: 00000000000000000000000001000000:01BB x 0A x x x x x 93\n")
            (projects.PROC / "42").mkdir()
            boot = projects.PROC / "sys/kernel/random/boot_id"
            boot.parent.mkdir(parents=True)
            boot.write_text("boot")
            with patch.object(projects, "owner", side_effect=PermissionError), \
                    patch.object(projects.os, "geteuid", return_value=1000, create=True), \
                    patch.object(projects.os, "readlink", return_value="net"):
                data = projects.snapshot()
            self.assertEqual(data["identity"], self.data["identity"])
            self.assertEqual([(r["ip"], r["port"]) for r in data["listeners"]],
                             [("127.0.0.1", 80), ("::1", 443)])
            self.assertTrue(all(r["pid"] == 0 and not r["can_stop"] for r in data["listeners"]))

    def test_cwd_and_pid_reuse(self):
        path = MagicMock()
        path.name = "42"
        path.stat.return_value.st_uid = 1000
        child = path.__truediv__.return_value
        child.iterdir.return_value = [object()]
        child.read_text.return_value = "demo\n"
        child.read_bytes.return_value = b"42 (a ) b) S " + b"0 " * 18 + b"200"
        self.assertEqual(projects.birth(path), 200)
        with patch.object(projects, "process_hint", return_value="Rust"), \
                patch.object(projects.os, "geteuid", return_value=1000, create=True), \
                patch.object(projects.os, "readlink", side_effect=["socket:[51]", "/srv/api test"] * 2):
            hits, owner = projects.owner(path, {"51"})
            self.assertEqual(hits, {"51"})
            self.assertEqual(owner["cwd"], "/srv/api test")
            self.assertEqual(owner["hint"], "Rust")
            with patch.object(projects, "birth", side_effect=[200, 201]):
                self.assertIsNone(projects.owner(path, {"51"}))

    def test_only_classification_is_returned_for_development_processes(self):
        with tempfile.TemporaryDirectory() as folder:
            proc = Path(folder)
            for exe, args, expected in [
                ("/usr/bin/node", b"node\0/srv/app/node_modules/vite/bin/vite.js\0--key=secret", "Vite"),
                ("/usr/bin/node", b"node\0/srv/node_modules/next/dist/bin/next\0dev", "Next"),
                ("/usr/bin/node", b"node\0/srv/api/server.js\0--key=secret", "Api"),
                ("/srv/orders/target/release/orders", b"orders", "Rust"),
                ("/home/test/.vscode-server/bin/node", b"node\0extensionHost", "Background"),
                ("/usr/bin/sshd", b"sshd", "None"),
            ]:
                with self.subTest(exe=exe), patch.object(projects.os, "readlink", return_value=exe):
                    (proc / "cmdline").write_bytes(args)
                    self.assertEqual(projects.process_hint(proc, "demo", self.rules), expected)

    def test_missing_runtime_details_do_not_drop_the_listener(self):
        with tempfile.TemporaryDirectory() as folder, \
                patch.object(projects.os, "readlink", side_effect=PermissionError):
            self.assertEqual(projects.process_hint(Path(folder), "node", self.rules), "None")

    def test_panel_rules_reach_snapshot_without_changing_processes(self):
        with patch.object(projects.sys, "platform", "linux"), \
                patch.object(projects, "snapshot", return_value=self.data) as snapshot, \
                patch.object(projects, "change") as change, redirect_stdout(io.StringIO()):
            projects.main({"rules": self.rules})
            snapshot.assert_called_once_with(self.rules)
            change.assert_not_called()

    def test_npm_parent_through_shell_uses_confirmed_script_and_package_name(self):
        with tempfile.TemporaryDirectory() as folder, patch.object(projects, "PROC", Path(folder)), \
                patch.object(projects.os, "geteuid", return_value=Path(folder).stat().st_uid, create=True), \
                patch.object(projects.os, "O_NONBLOCK", 0, create=True), \
                patch.object(projects.os, "O_NOFOLLOW", 0, create=True):
            cwd = Path(folder) / "测试 web"
            cwd.mkdir()
            (cwd / "package.json").write_text(json.dumps({
                "name": "@demo/web", "scripts": {"dev": "vite --port 5182"}
            }), encoding="utf-8")
            for pid, parent, title, command in [
                (42, 41, "node", b"node\0node_modules/vite/bin/vite.js\0"),
                (41, 40, "sh", b"sh\0-c\0vite --port 5182\0"),
                (40, 1, "npm run dev", b"npm run dev\0\0\0"),
            ]:
                proc = Path(folder) / str(pid)
                proc.mkdir()
                (proc / "stat").write_text(f"{pid} (proc) S {parent} " + "0 " * 17 + str(pid))
                (proc / "comm").write_text(title)
                (proc / "cmdline").write_bytes(command)
            listener = Path(folder) / "42"
            self.assertEqual(projects.identify(listener, "node", str(cwd), "Vite"),
                             ("@demo/web", "npm run dev"))
            (proc / "cmdline").write_bytes(b"npm run dev -- --token secret\0")
            self.assertEqual(projects.identify(listener, "node", str(cwd), "Vite")[1], "")
            (proc / "cmdline").write_bytes(b"npm run missing\0")
            self.assertEqual(projects.identify(listener, "node", str(cwd), "Vite")[1], "")
            (proc / "cmdline").write_bytes(b"npm run dev -- --port 8123\0")
            self.assertEqual(projects.identify(listener, "node", str(cwd), "Vite")[1],
                             "npm run dev -- --port 8123")
            (proc / "stat").write_text("40 (proc) S 1 " + "0 " * 17 + "900")
            self.assertEqual(projects.identify(listener, "node", str(cwd), "Vite")[1], "")

    def test_simple_backend_launchers_exclude_secrets_and_external_files(self):
        with tempfile.TemporaryDirectory() as folder:
            cwd = Path(folder)
            for name in ("server.py", "server.jar", "app.js", "Cargo.toml"):
                (cwd / name).touch()
            for command, expected in [
                ("/usr/bin/python3 server.py", "python3 server.py"),
                ("python -m uvicorn api:app --port 8080", "python -m uvicorn api:app --port 8080"),
                ("java -jar server.jar", "java -jar server.jar"),
                ("node app.js", "node app.js"),
                ("python3 server.py --password secret", ""),
                ("python3 ../outside.py", ""),
                ("java -jar missing.jar", ""),
                ("node app.js && reboot", ""),
            ]:
                with self.subTest(command=command):
                    self.assertEqual(projects.direct_command(cwd, command.split(), False), expected)

    def test_verify_rejects_wrong_host_shared_port_pid_or_new_listener(self):
        projects.verify(self.stop, self.data)
        for data in [
            dict(self.data, identity="other-host"),
            dict(self.data, listeners=[dict(self.row, birth=201)]),
            dict(self.data, listeners=[dict(self.row, can_stop=False)]),
            dict(self.data, listeners=[self.row, dict(self.row, port=443)]),
            dict(self.data, listeners=[self.row, dict(self.row, pid=99)]),
            dict(self.data, listeners=[]),
        ]:
            with self.subTest(data=data), self.assertRaises(ValueError):
                projects.verify(self.stop, data)

    def test_stop_uses_verified_pidfd_only(self):
        with patch.object(projects, "snapshot", return_value=self.data), \
                patch.object(projects.os, "pidfd_open", return_value=73, create=True), \
                patch.object(projects.signal, "pidfd_send_signal", create=True) as send, \
                patch.object(projects.os, "close") as close, \
                patch.object(projects.time, "sleep"), patch.object(projects, "sockets", return_value=[]):
            self.assertEqual(projects.change(self.stop), "")
            send.assert_called_once_with(73, projects.signal.SIGTERM)
            close.assert_called_once_with(73)
            self.row["birth"] += 1
            with self.assertRaises(ValueError):
                projects.change(self.stop)
            send.assert_called_once()
            self.assertEqual(close.call_count, 2)

    def test_command_and_directory_are_separate_and_busy_port_blocks_launch(self):
        req = dict(self.stop, pid=None, command="npm run dev", directory="/srv/a 'test' & b", expected=[])
        with patch.object(projects, "snapshot", return_value=self.data), \
                patch.object(projects.subprocess, "Popen") as popen, \
                patch.object(projects.time, "sleep"), \
                patch.object(projects, "sockets", return_value=[("0.0.0.0", 80, "91")]):
            with self.assertRaises(ValueError):
                projects.change(req)
            popen.assert_not_called()
            self.data["listeners"] = []
            popen.return_value.poll.return_value = None
            self.assertEqual(projects.change(req), "")
            self.assertEqual(popen.call_args.args[0], ["/bin/sh", "-c", req["command"]])
            self.assertEqual(popen.call_args.kwargs["cwd"], req["directory"])
            self.assertTrue(popen.call_args.kwargs["start_new_session"])

    def test_scan_is_read_only_and_reports_permission_errors(self):
        with patch.object(projects.sys, "platform", "linux"), patch.object(projects, "change") as change, \
                patch.object(projects, "snapshot", side_effect=PermissionError), \
                redirect_stdout(io.StringIO()) as output:
            projects.main({"change": None})
            self.assertIn("无权", json.loads(output.getvalue())["error"])
            change.assert_not_called()


if __name__ == "__main__":
    unittest.main()
