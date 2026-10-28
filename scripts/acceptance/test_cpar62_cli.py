"""Pure oracle regressions. These tests do not execute or impersonate an actual client."""
from pathlib import Path
import json
import runpy
import subprocess
import tempfile
import unittest
from unittest import mock


DRIVER = runpy.run_path(str(Path(__file__).with_name("cpar62-cli.py")))
READBACK = DRIVER["c4_readback_matches_presence"]


class HarnessEnvironmentTests(unittest.TestCase):
    def test_private_temp_root_reaches_sandboxed_harness(self):
        run = DRIVER["run_qualification"]
        with tempfile.TemporaryDirectory() as temporary:
            lane = Path(temporary).resolve()
            output = lane / "run"
            build = subprocess.CompletedProcess([], 0, json.dumps({
                "reason": "compiler-artifact", "executable": "/usr/bin/true",
                "profile": {"test": True}}) + "\n", "")
            with mock.patch.dict(run.__globals__, installed_manifest=lambda: {}), \
                    mock.patch("sys.platform", "darwin"), \
                    mock.patch("tempfile.gettempdir", return_value=str(lane)), \
                    mock.patch("subprocess.run", side_effect=[build, RuntimeError("identity boundary")]) as execute:
                with self.assertRaisesRegex(RuntimeError, "identity boundary"):
                    run(str(output))
            identity_env = execute.call_args_list[1].kwargs["env"]
            self.assertEqual(identity_env.get("TMPDIR"), str(lane))
            profile = (output / "isolated.sb").read_text()
            self.assertIn(f'(allow file-write* (subpath {json.dumps(str(lane))})', profile)
            self.assertIn('(deny network-outbound)', profile)
            self.assertEqual(identity_env["HOME"], str(output / "identity-home"))


class C4PresenceTests(unittest.TestCase):
    def test_later_absence_needs_independent_no_capture_proof(self):
        self.assertTrue(READBACK({"fields": {"client_metadata": {"present": False}},
                                 "c4": {"present": False, "absent_field_no_capture": True}}))
        self.assertFalse(READBACK({"fields": {"client_metadata": {"present": False}},
                                  "c4": {"present": False, "receipt": "UNKNOWN"}}))

    def test_present_field_needs_exact_raw_readback(self):
        row = {"fields": {"client_metadata": {"present": True}},
               "c4": {"present": True, "exact_raw_readback": True}}
        self.assertTrue(READBACK(row))
        row["c4"].pop("exact_raw_readback")
        self.assertFalse(READBACK(row))
        row["c4"] = {"present": False, "absent_field_no_capture": True}
        self.assertFalse(READBACK(row))

    def test_common_missing_fields_cannot_pass(self):
        self.assertFalse(READBACK({}))
        self.assertFalse(READBACK({"fields": {"client_metadata": {}}, "c4": {}}))


if __name__ == "__main__":
    unittest.main()
