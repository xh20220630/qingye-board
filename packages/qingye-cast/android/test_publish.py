import hashlib
import unittest

from publish import APK, PREFIX, manifest, plan


def asset(name, code, data):
    sha = hashlib.sha256(data).hexdigest()
    return dict(name=name, size=len(data), label=f"android-{code}-{sha}", digest="sha256:" + sha)


class ChannelTest(unittest.TestCase):
    def setUp(self):
        self.initial = dict(tag_name=PREFIX + "1.1.10", assets=[asset(APK, 10010, b"old")])
        self.remote = dict(tagName=PREFIX + "1.1.11", assets=[
            asset(APK, 10011, b"stable"), asset("QingyeCast-1.1.11.apk", 10011, b"stable"),
        ])
        self.stable = manifest(self.initial, "1.1.11", 11, self.remote, b"stable", ["channels"])

    def test_multiple_previews_and_promotion(self):
        record = self.stable
        for i in range(1, 13):
            run = i + 11
            version = f"1.1.11-preview.{i}"
            self.assertEqual(plan(record, "1.1.11", run), (version, 10011, i))
            apk = version.encode()
            name = f"QingyeCast-{version}.apk"
            self.remote["assets"].append(asset(name, 10011, apk))
            record = manifest(record, "1.1.11", run, self.remote, apk, ["preview"])
            self.assertEqual(record["assets"][0], self.stable["assets"][0])
            self.assertEqual(record["assets"][1]["name"], name)
            self.assertEqual(record["assets"][1]["changes"], ["preview"])
            self.assertEqual(record["changes"], ["channels"])
            self.assertIsNone(plan(record, "1.1.11", run))
        self.assertEqual(len(self.remote["assets"]), 14)
        self.assertEqual(plan(record, "1.1.12", 24), ("1.1.12", 10024, 0))

    def test_reject_invalid_or_earlier_version(self):
        for base in ["1.1.10", "1.1.11-preview.1", "../1.1.12"]:
            with self.assertRaises(ValueError):
                plan(self.stable, base, 12)

    def test_reject_mismatched_release(self):
        with self.assertRaises(ValueError):
            manifest(self.initial, "1.1.11", 11, self.remote, b"other", [])
        self.remote["assets"].append(asset("QingyeCast-1.1.11-preview.1.apk", 10011, b"test"))
        self.remote["assets"][0] = asset(APK, 10011, b"replaced")
        with self.assertRaises(ValueError):
            manifest(self.stable, "1.1.11", 12, self.remote, b"test", [])
