"""只使用临时文章目录与模拟 Compose，禁止触碰实际部署。"""
import importlib.util
import os
from pathlib import Path
import subprocess
import tempfile
import unittest
from unittest.mock import patch

spec = importlib.util.spec_from_file_location("publish", Path(__file__).parents[1] / "src/remote/publish.py")
publish = importlib.util.module_from_spec(spec)
spec.loader.exec_module(publish)
TEXT = '---\ntitle: "示例：第一篇"\npublished: 2026-12-26\ndraft: false\n---\n\n第一段\n---\n第二段\n'


class Publication(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.project = Path(tmp.name).resolve()
        self.root = self.project / "src/content/posts"
        self.root.mkdir(parents=True)
        (self.project / "compose.yaml").touch()
        (self.project / ".env.docker").touch()
        self.site = dict(project=str(self.project), posts="src/content/posts",
                         service="blog", url="https://blog.example.org")
        self.steps = []
        self.fail = []

        def fake_run(args, **kwargs):
            self.assertEqual(args[:6], ["docker", "compose", "--env-file", ".env.docker", "-f", "compose.yaml"])
            self.assertEqual(args[-1], "blog")
            self.assertEqual(kwargs["cwd"], self.project)
            self.assertEqual(kwargs["env"]["SITE_URL"], self.site["url"])
            action = args[6]
            self.steps.append(action)
            if action == "up":
                self.assertIn("--no-deps", args)
                self.assertIn("--wait", args)
            code = 0
            if self.fail and action == self.fail[0]:
                self.fail.pop(0)
                code = 1
            return subprocess.CompletedProcess(args, code, stdout=b"container-id\n")

        docker = patch.object(publish.subprocess, "run", side_effect=fake_run)
        docker.start()
        self.addCleanup(docker.stop)
        if os.name == "nt":
            change = patch.object(publish, "change", publish.update_locked)
            change.start()
            self.addCleanup(change.stop)

    def request(self, op, **kwargs):
        return publish.handle(dict(site=self.site, op=op, **kwargs))

    def test_create_list_update_hide_delete(self):
        self.request("check")
        self.assertEqual(self.steps, ["ps"])
        p = self.request("put", path="demo.md", version="", text=TEXT)["post"]
        self.assertEqual(self.steps[-3:], ["ps", "build", "up"])
        self.assertEqual([p], self.request("list")["posts"])
        read = self.request("read", path="demo.md")["post"]
        self.assertEqual(read["body"], "\n第一段\n---\n第二段\n")
        updated = self.request("put", path=p["path"], version=p["version"],
                               text=TEXT.replace("false", "true"))["post"]
        self.assertNotEqual(p["version"], updated["version"])
        self.request("delete", path=p["path"], version=updated["version"])
        self.assertEqual(self.request("list")["posts"], [])

    def test_protect_existing_or_changed_source(self):
        path = self.root / "demo.md"
        path.write_bytes(TEXT.encode())
        for version in ("", "stale"):
            with self.assertRaisesRegex(publish.PublishError, "变更"):
                self.request("put", path="demo.md", version=version, text="no")
        with self.assertRaises(publish.PublishError):
            self.request("delete", path="demo.md", version="stale")
        self.assertEqual(path.read_bytes(), TEXT.encode())
        self.assertNotIn("build", self.steps)

    def test_build_failure_rolls_back_create_and_delete(self):
        self.fail = ["build"]
        with self.assertRaisesRegex(publish.PublishError, "已恢复"):
            self.request("put", path="demo.md", version="", text=TEXT)
        self.assertFalse((self.root / "demo.md").exists())
        p = self.request("put", path="demo.md", version="", text=TEXT)["post"]
        self.fail = ["build"]
        with self.assertRaisesRegex(publish.PublishError, "已恢复"):
            self.request("delete", path=p["path"], version=p["version"])
        self.assertEqual((self.root / "demo.md").read_bytes(), TEXT.encode())

    def test_start_failure_rebuilds_previous_site(self):
        p = self.request("put", path="demo.md", version="", text=TEXT)["post"]
        self.fail = ["up"]
        with self.assertRaisesRegex(publish.PublishError, "已恢复"):
            self.request("put", path=p["path"], version=p["version"], text=TEXT + "编辑")
        self.assertEqual(self.steps[-4:], ["build", "up", "build", "up"])
        self.assertEqual((self.root / "demo.md").read_bytes(), TEXT.encode())

    def test_read_only_library_needs_no_docker(self):
        path = self.root / "existing.md"
        path.write_bytes(TEXT.encode())
        self.fail = ["ps"]
        post = self.request("list")["posts"][0]
        self.assertIn("第一段", self.request("read", path=post["path"])["post"]["body"])
        self.assertEqual(self.steps, [])
        with self.assertRaisesRegex(publish.PublishError, "Compose"):
            self.request("delete", path=post["path"], version=post["version"])
        self.assertEqual(path.read_bytes(), TEXT.encode())

    def test_external_change_during_build_is_preserved(self):
        path = self.root / "demo.md"
        def change_source(project, site, args, timeout):
            if args[0] == "build":
                path.write_bytes(b"external change")
        with patch.object(publish, "compose", side_effect=change_source):
            with self.assertRaisesRegex(publish.PublishError, "外部修改"):
                self.request("put", path="demo.md", version="", text=TEXT)
        self.assertEqual(path.read_bytes(), b"external change")

    def test_nested_mdx_and_invalid_inputs(self):
        (self.root / "sub").mkdir()
        (self.root / "sub/旧文.mdx").write_bytes(TEXT.replace("\n", "\r\n").encode("utf-8-sig"))
        self.assertEqual(self.request("list")["posts"][0]["path"], "sub/旧文.mdx")
        for name in ("../other.md", "/etc/a.md", "x\\demo.md", "demo.txt", "sub/../../x.md"):
            with self.assertRaises(publish.PublishError):
                self.request("read", path=name)
        self.site["service"] = "--all"
        with self.assertRaises(publish.PublishError):
            self.request("check")


if __name__ == "__main__":
    unittest.main()
