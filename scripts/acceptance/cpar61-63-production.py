#!/usr/bin/env python3
"""Bounded stock-process #61/#63 failure-Usage and summary regression, synthetic only.

Reuses the #65 TLS receiver, OS fence, management seed, readers and backup operator.
No test qualification is enabled in the serving binary. No historical binary runs.
"""
import argparse
import importlib.util
import json
import os
from pathlib import Path
import shutil
import sqlite3

spec = importlib.util.spec_from_file_location(
    "cpar65", Path(__file__).with_name("cpar65-process-recovery.py"))
base = importlib.util.module_from_spec(spec)
spec.loader.exec_module(base)


class FailedJsonProvider(base.Provider):
    def do_POST(self):
        raw = self.rfile.read(int(self.headers.get("Content-Length", "0")))
        body = json.loads(raw)
        assert self.path == "/v1/responses" and not body.get("stream")
        assert self.headers.get("Host") == base.HOST
        assert self.headers.get("Authorization") == "Bearer " + self.server.materials["native"]
        assert body["model"] == self.headers.get("x-grok-model-override") == "grok-4.5"
        with self.server.lock:
            ordinal = len(self.server.receives) + 1
            self.server.receives.append({"method": "POST", "path": self.path,
                "native": True, "case": "failed_json", "native_status": "failed",
                "request_sha256": base.sha(raw), "model": body["model"], "stream": False})
        wire = ('{"id":"native-65-' + str(ordinal) + '","object":"response",'
                '"model":"grok-4.5","status":"failed","output":[],"usage":'
                + base.RAW_USAGE + ',"error":{"code":"server_error",'
                '"message":"PRIVATE_FAILURE_61"}}').encode()
        self.send_response(200)
        self.send_header("Content-Type", "application/json")
        self.send_header("Content-Length", str(len(wire)))
        self.send_header("Connection", "close")
        self.end_headers()
        self.wfile.write(wire)


def restore_delta(matrix):
    matrix.start("current", "backup-source")
    before = matrix.snapshot("before-backup")
    artifact = matrix.root / "failed-json-and-summary.encrypted"
    matrix.operator("encrypted_backup", output=artifact)
    matrix.report["backup"] = {"sha256": base.sha(artifact.read_bytes()),
                               "bytes": artifact.stat().st_size}
    matrix.stop()
    source = matrix.state
    matrix.state = matrix.root / "restore-host"
    matrix.state.mkdir(mode=0o700)
    matrix.start("current", "restore-host")
    for path in ("/admin/restores/preflight", "/admin/restores"):
        value = matrix.api("POST", path, artifact.read_bytes(),
            200 if path.endswith("preflight") else 202,
            {"Content-Type": "application/octet-stream"})
        if path == "/admin/restores":
            matrix.check("restore creates independent target", value["state"] == "complete")
    matrix.stop()
    target = matrix.state / "restore-target.sqlite3"
    matrix.state = matrix.root / "restored-serving"
    matrix.state.mkdir(mode=0o700)
    shutil.copy2(target, matrix.db)
    matrix.start("current", "restored-serving")
    matrix.check("new process adopts complete original state",
                 matrix.snapshot("restored-serving") == before)
    matrix.verify_reads("restored")
    matrix.replay_pair(matrix.records[-1], retained=True)
    matrix.verify_reads("restored-after-replay")
    matrix.report["restoration"] = {"source_state": str(source),
        "management_target": str(target), "adopted_control_database": str(matrix.db),
        "replacement": False, "new_serving_pid": matrix.process.pid}
    matrix.stop()


def run(matrix):
    matrix.isolation()
    matrix.start("current", "stock-initial")
    matrix.check("stock process creates schema42", matrix.schema() == 42)
    matrix.seed()
    matrix.capture("ordinary")
    for stream in (False, True):
        matrix.capture("usage", stream)
        matrix.capture("summary", stream)
    matrix.peer.RequestHandlerClass = FailedJsonProvider
    item = matrix.capture("usage")
    with sqlite3.connect(matrix.db) as database:
        matrix.check("initial failed JSON evidence uses active key1", database.execute(
            "SELECT key_version FROM native_usage_evidence WHERE attempt_id=?",
            [item["attempt"]]).fetchone() == (1,))
    matrix.stop()
    before = matrix.snapshot("before-restart")
    matrix.start("current", "stock-restarted")
    matrix.check("restart preserves all captured state", matrix.snapshot("after-restart") == before)
    matrix.verify_reads("restarted")
    matrix.stop()
    matrix.active = 2
    matrix.start("current", "stock-key2")
    matrix.verify_reads("key2-reads-old")
    item = matrix.capture("usage")
    with sqlite3.connect(matrix.db) as database:
        matrix.check("new failed JSON evidence uses active key2", database.execute(
            "SELECT key_version FROM native_usage_evidence WHERE attempt_id=?",
            [item["attempt"]]).fetchone() == (2,))
    matrix.verify_reads("key2-reads-new")
    count = len(matrix.peer.receives)
    matrix.stop()
    restore_delta(matrix)
    matrix.check("readback and restore never invoke Provider", len(matrix.peer.receives) == count == 7)
    native = sum(row.get("native", False) for row in matrix.peer.receives)
    matrix.check("fixed Build requests retain TLS hostname verification",
                 matrix.peer.snis.count(base.HOST) == native
                 and all(name in (None, base.HOST) for name in matrix.peer.snis))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ("current-binary", "support-binary", "current-source", "output"):
        parser.add_argument("--" + name, required=True, type=Path)
    args = parser.parse_args()
    os.umask(0o077)
    # The reused constructor has legacy source labels; neither legacy binary is executed.
    args.historical_binary, args.historical_source = args.current_binary, args.current_source
    matrix = base.Matrix(args)
    matrix.report.update(scope="stock_schema42_failed_json_summary_delta", status="RUNNING",
        field_admission="NOT_ADMITTED", fixed_service_continuation="UNKNOWN",
        actual_clients="NOT_RUN", production_configuration="UNCHANGED",
        historical_binary_executed=False)
    matrix.report["sources"].pop("schema35")
    matrix.report["binaries"].pop("schema35")
    matrix.report["fixture_inputs"] = {str(path): base.sha(path.read_bytes()) for path in (
        Path(__file__), args.current_source / "scripts/acceptance/cpar65-process-recovery.py",
        args.current_source / "scripts/acceptance/cpar-device-loopback.c")}
    try:
        run(matrix)
        matrix.report["status"] = "PASS_LOCAL_CONTROLLED"
    except BaseException as error:
        matrix.report.update(status="FAIL", failure_type=type(error).__name__)
        raise
    finally:
        if matrix.process is not None:
            matrix.stop()
        matrix.save()
        matrix.peer.shutdown()
        matrix.peer.server_close()


if __name__ == "__main__":
    main()
