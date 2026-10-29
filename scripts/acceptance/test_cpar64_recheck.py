#!/usr/bin/env python3
"""Bounded regression checks for the #64 current/historical acceptance modes."""
import importlib.util
import json
import os
from pathlib import Path
import sqlite3
import tempfile
from types import SimpleNamespace
import unittest
from unittest.mock import patch


def load(name, filename):
    spec = importlib.util.spec_from_file_location(name, Path(__file__).with_name(filename))
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


claude = load("claude64", "cpar64-claude.py")
recovery = load("recovery64", "cpar64-metadata-recovery.py")


class RecheckTests(unittest.TestCase):
    def test_binary_drift_stops_before_client_or_sandbox_execution(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            entry = root / "changed-client"
            entry.write_bytes(b"different executable")
            with patch.object(claude, "ENTRY", entry), patch.object(claude, "fenced") as run:
                with self.assertRaisesRegex(RuntimeError, "binary drift"):
                    claude.freeze(root)
                run.assert_not_called()
            self.assertFalse((root / "claude").exists())

    def test_d2_child_keeps_four_controls_and_private_home(self):
        with tempfile.TemporaryDirectory() as directory:
            parent = Path(directory)
            root = parent / "case"
            root.mkdir()
            binary = parent / "claude"
            binary.write_bytes(b"synthetic test binary; never executed")
            (parent / "client-identity.json").write_text(json.dumps(
                {"frozen": str(binary), "sha256": claude.digest(binary)}))
            with patch.dict(os.environ, {"CPAR64_D2": "1", "CPAR64_TEST_KEY": "synthetic"}), \
                    patch.object(claude, "isolation"), patch.object(claude, "stream_client") as run:
                claude.client(root, "http://127.0.0.1:12345", "standard")
            env = run.call_args.args[3]
            for name in ("DISABLE_PROMPT_CACHING", "CLAUDE_CODE_DISABLE_THINKING",
                         "CLAUDE_CODE_DISABLE_NONSTREAMING_FALLBACK"):
                self.assertEqual(env[name], "1")
            self.assertEqual(env["CLAUDE_CODE_MAX_RETRIES"], "0")
            self.assertEqual(env["HOME"], str(root.resolve() / "home"))
            self.assertNotIn("CODEX_HOME", env)
            self.assertNotIn("ANTHROPIC_API_KEY", json.loads((root / "configuration.json").read_text()))

    def migration_case(self):
        temporary = tempfile.TemporaryDirectory()
        self.addCleanup(temporary.cleanup)
        database = Path(temporary.name) / "synthetic.sqlite3"
        connection = sqlite3.connect(database)
        self.addCleanup(connection.close)
        for table in ("model_routes", "upstream_endpoints"):
            connection.execute("CREATE TABLE " + table + " (id TEXT, retained BLOB)")
            connection.execute("INSERT INTO " + table + " VALUES ('original', X'010203')")
        connection.commit()
        state = SimpleNamespace(db=database, report={"snapshots": {}}, save=lambda: None,
                                check=lambda label, condition: self.assertTrue(condition, label))
        before = recovery.base.Matrix.snapshot(state, "before")
        connection.execute("ALTER TABLE model_routes ADD COLUMN selection_policy TEXT NOT NULL DEFAULT 'legacy'")
        connection.execute("ALTER TABLE upstream_endpoints ADD COLUMN request_policy_json TEXT NOT NULL DEFAULT '{}'")
        connection.commit()
        return connection, state, before

    def test_schema42_preserves_old_rows_and_admits_only_documented_defaults(self):
        connection, state, before = self.migration_case()
        after = recovery.base.Matrix.snapshot(state, "after")
        self.assertNotEqual(before, after)
        self.assertEqual(recovery.migration_projection(connection, before, after), before)
        self.assertIn("selection_policy", after["model_routes"]["columns"])

    def test_schema42_old_ciphertext_change_remains_a_failure(self):
        connection, state, before = self.migration_case()
        connection.execute("UPDATE model_routes SET retained=X'040506'")
        connection.commit()
        after = recovery.base.Matrix.snapshot(state, "after")
        self.assertNotEqual(recovery.migration_projection(connection, before, after), before)

    def test_schema42_nondefault_new_column_is_rejected(self):
        connection, state, before = self.migration_case()
        connection.execute("UPDATE model_routes SET selection_policy='round_robin'")
        connection.commit()
        with self.assertRaisesRegex(AssertionError, "non-default migration value"):
            recovery.migration_projection(connection, before, recovery.base.Matrix.snapshot(state, "after"))

    def test_schema42_unexpected_column_is_rejected(self):
        connection, state, before = self.migration_case()
        connection.execute("ALTER TABLE model_routes ADD COLUMN unexpected TEXT")
        connection.commit()
        with self.assertRaisesRegex(AssertionError, "unexpected migration columns"):
            recovery.migration_projection(connection, before, recovery.base.Matrix.snapshot(state, "after"))


if __name__ == "__main__":
    unittest.main()
