"""Driver regressions; harmless subprocesses only, never an actual CLI or Provider."""
from pathlib import Path
import json
import runpy
import subprocess
import socket
import os
import signal
import select
import time
import sys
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
            self.assertNotIn('(allow network-', (output / "identity.sb").read_text())


class ClientLaunchTests(unittest.TestCase):
    def test_supervisor_stop_reaps_native_that_ignores_sigterm(self):
        self.assert_worker_reaps_native("running")

    def test_supervisor_stop_during_existing_native_cleanup(self):
        self.assert_worker_reaps_native("cleanup")

    def assert_worker_reaps_native(self, phase):
        worker_code = """import runpy,signal,subprocess,sys,time
m=runpy.run_path(sys.argv[1])
def stop(signum,frame):
 time.sleep(.2)  # make the former two-five-second-deadline race deterministic
 m['terminate_worker'](signum,frame)
signal.signal(signal.SIGTERM,stop)
p=subprocess.Popen([sys.executable,'-c',
 "import signal,time;signal.signal(signal.SIGTERM,signal.SIG_IGN);print('ready',flush=True);time.sleep(30)"],
 stdout=subprocess.PIPE,stderr=subprocess.DEVNULL,text=True,start_new_session=True)
assert p.stdout.readline().strip()=='ready'
print(p.pid,flush=True)
if sys.argv[2]=='cleanup':m['stop_process'](p)
else:
 try:p.wait()
 finally:m['stop_process'](p)
"""
        native_pid = None
        worker = subprocess.Popen([sys.executable, "-c", worker_code,
            str(Path(__file__).with_name("cpar62-cli.py").resolve()), phase],
            stdout=subprocess.PIPE, stderr=subprocess.DEVNULL, text=True, start_new_session=True)
        try:
            self.assertTrue(select.select([worker.stdout], [], [], 5)[0])
            native_pid = int(worker.stdout.readline())
            if phase == "cleanup":
                time.sleep(.2)
            DRIVER["stop_process"](worker)
            self.assertEqual(worker.returncode, 128 + signal.SIGTERM)
            with self.assertRaises(ProcessLookupError):
                os.kill(native_pid, 0)
        finally:
            DRIVER["stop_process"](worker)
            worker.stdout.close()
            if native_pid is not None:
                try:
                    os.killpg(native_pid, signal.SIGKILL)
                except ProcessLookupError:
                    pass

    def test_unqualified_timeout_preserves_partial_output_and_still_fails(self):
        client = DRIVER["client"]
        process = mock.Mock()
        process.communicate.side_effect = subprocess.TimeoutExpired(
            ["codex"], 65, output=b'partial output\n', stderr=b'partial error\n')
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary).resolve()
            with mock.patch.dict(client.__globals__, client_fence=lambda *_: [], stop_process=mock.Mock()), \
                    mock.patch.dict("os.environ", CPAR62_TEST_KEY="synthetic"), \
                    mock.patch("subprocess.Popen", return_value=process) as launch:
                with self.assertRaisesRegex(RuntimeError, "timed out after 65 seconds"):
                    client("codex", "unqualified", str(root), "http://127.0.0.1:12345/v1")
            receipt = json.loads((root / "client.json").read_text())
            self.assertEqual(receipt["exit"], 1)
            self.assertEqual(receipt["stdout"], "partial output\n")
            self.assertEqual((root / "client.stderr.log").read_text(), "partial error\n")
            process.communicate.assert_called_once_with(timeout=65)
            self.assertEqual(launch.call_args.kwargs["env"]["NO_PROXY"], "127.0.0.1")

    def test_non_loopback_or_ambiguous_base_is_rejected(self):
        for base in ("https://127.0.0.1:123/v1", "http://localhost:123/v1",
                     "http://example.invalid:123/v1", "http://127.0.0.1/v1",
                     "http://key@127.0.0.1:123/v1", "http://127.0.0.1:123/v1?x=1"):
            with self.subTest(base=base), self.assertRaises(ValueError):
                DRIVER["loopback_port"](base)

    def test_harness_receives_worker_failure_and_logs(self):
        # Real file handoff in both directions; replace only the native-client
        # worker with a harmless process. Its failure must reach the harness.
        harness = """import json,os,subprocess,sys
from pathlib import Path
root=Path.cwd();(root/'pi-standard').mkdir()
result=subprocess.run([sys.executable,sys.argv[1],'client','pi','standard',
 str(root/'pi-standard'),'http://127.0.0.1:12345/v1'],capture_output=True,text=True)
assert result.returncode==7,(result.returncode,result.stderr)
assert result.stdout=='worker stdout\\n',result.stdout
assert result.stderr=='worker stderr\\n',result.stderr
"""
        popen = subprocess.Popen

        def launch(command, **kwargs):
            if "client-worker" in command:
                command = [sys.executable, "-c", "import sys;print('worker stdout');"
                           "print('worker stderr',file=sys.stderr);sys.exit(7)"]
            return popen(command, **kwargs)

        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary).resolve()
            env = {"PATH": "/usr/bin:/bin", "CPAR62_RUN": str(root), "CPAR62_TEST_KEY": "synthetic"}
            with (root / "harness.log").open("w") as log, mock.patch("subprocess.Popen", side_effect=launch):
                result = DRIVER["run_harness"]([sys.executable, "-c", harness,
                    str(Path(__file__).with_name("cpar62-cli.py").resolve())], root, env, log)
            self.assertEqual(result.returncode, 0, (root / "harness.log").read_text())
            self.assertEqual(json.loads((root / "client-launches/pi-standard/exit.json").read_text()), {"exit": 7})

    @unittest.skipUnless(sys.platform == "darwin", "requires macOS Seatbelt")
    def test_fence_allows_owned_port_and_denies_other_port_and_profile_writes(self):
        probe = """import errno,os,socket,subprocess,sys
s=socket.create_connection(('127.0.0.1',int(sys.argv[1])));s.sendall(b'owned');s.close()
# A descendant has the same network and file fence.
subprocess.run([sys.executable,'-c', '''import errno,os,socket,sys
try:
 s=socket.create_connection(('127.0.0.1',int(sys.argv[1])));raise RuntimeError('escaped port')
except OSError as e:assert e.errno==errno.EPERM
try:
 fd=os.open(sys.argv[2],os.O_WRONLY);raise RuntimeError('profile writable')
except OSError as e:assert e.errno==errno.EPERM
''',sys.argv[2],sys.argv[3]],check=True)
"""
        with tempfile.TemporaryDirectory() as temporary, socket.socket() as allowed, socket.socket() as blocked:
            root = Path(temporary).resolve() / "case"
            (root / "work").mkdir(parents=True)
            for listener in (allowed, blocked):
                listener.bind(("127.0.0.1", 0))
                listener.listen(1)
            port = allowed.getsockname()[1]
            command = DRIVER["client_fence"](root, f"http://127.0.0.1:{port}/v1")
            result = subprocess.run(command + ["/usr/bin/python3", "-c", probe, str(port),
                str(blocked.getsockname()[1]), command[2]], cwd=root / "work",
                capture_output=True, text=True, timeout=5)
            self.assertEqual(result.returncode, 0, result.stderr)
            allowed.settimeout(1)
            with allowed.accept()[0] as connection:
                self.assertEqual(connection.recv(5), b"owned")
            receipt = json.loads((root / "isolation.json").read_text())
            self.assertEqual(receipt["exit"], 0)
            self.assertEqual(receipt["allowed_port"], port)
            self.assertEqual(len(json.loads(receipt["stdout"])), 5)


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


class LifecycleRecordingTests(unittest.TestCase):
    def test_recording_consumes_existing_eof_budget_and_preserves_timeout(self):
        wait = DRIVER["wait_for_eof"]
        process = mock.Mock(pid=123)
        process.wait.side_effect = subprocess.TimeoutExpired("native", 4.75)
        clock = [10_000_000_000]
        rows = []

        def record(path, proc, event, **fields):
            rows.append((proc.pid, event, fields))
            if event == "stdin_closed":
                clock[0] += 250_000_000

        with mock.patch.dict(wait.__globals__, lifecycle_event=record,
                             lifecycle_clock_ns=lambda: clock[0]):
            with self.assertRaises(subprocess.TimeoutExpired):
                wait(process, Path("unused"))
        process.wait.assert_called_once_with(timeout=4.75)
        self.assertEqual([row[1] for row in rows],
                         ["stdin_close_begin", "stdin_closed", "eof_timeout"])
        self.assertEqual(rows[1][2]["deadline_mono_ns"], 15_000_000_000)

    def test_lifecycle_clock_has_a_shared_origin_across_processes(self):
        before = DRIVER["lifecycle_clock_ns"]()
        child = subprocess.check_output([sys.executable, "-c",
            "import runpy,sys;print(runpy.run_path(sys.argv[1])['lifecycle_clock_ns']())",
            str(Path(__file__).with_name("cpar62-cli.py").resolve())], text=True)
        after = DRIVER["lifecycle_clock_ns"]()
        self.assertLessEqual(before, int(child))
        self.assertLessEqual(int(child), after)

    def test_exhausted_recording_budget_cannot_accept_a_late_exit(self):
        wait = DRIVER["wait_for_eof"]
        process = mock.Mock(pid=123, args=["harmless"])
        process.wait.return_value = 0
        clock = [10_000_000_000]
        events = []

        def record(path, proc, event, **fields):
            events.append(event)
            if event == "stdin_closed":
                clock[0] += 6_000_000_000

        with mock.patch.dict(wait.__globals__, lifecycle_event=record,
                             lifecycle_clock_ns=lambda: clock[0]):
            with self.assertRaises(subprocess.TimeoutExpired):
                wait(process, Path("unused"))
        process.wait.assert_not_called()
        self.assertEqual(events, ["stdin_close_begin", "stdin_closed", "eof_timeout"])

    def test_signal_during_cleanup_record_still_reaps_process(self):
        stop = DRIVER["stop_process"]
        process = mock.Mock(pid=123)
        process.poll.return_value = None

        def record(path, proc, event, **fields):
            if event == "cleanup_enter":
                raise SystemExit(143)

        with mock.patch.dict(stop.__globals__, lifecycle_event=record), \
                mock.patch("os.killpg") as kill:
            with self.assertRaises(SystemExit):
                stop(process, Path("unused"))
        kill.assert_called_once_with(123, signal.SIGKILL)
        process.wait.assert_called_once_with(timeout=5)

    def test_default_eof_wait_still_uses_five_seconds(self):
        process = mock.Mock(pid=123)
        process.wait.return_value = 0
        self.assertEqual(DRIVER["wait_for_eof"](process), 0)
        process.stdin.close.assert_called_once_with()
        process.wait.assert_called_once_with(timeout=5)

    def test_pid_records_are_distinct_and_natural_exit_is_not_cleanup(self):
        with tempfile.TemporaryDirectory() as temporary:
            log = Path(temporary) / "lifecycle.jsonl"
            for pid in (123, 456):
                process = mock.Mock(pid=pid)
                process.wait.return_value = 0
                self.assertEqual(DRIVER["wait_for_eof"](process, log), 0)
            rows = [json.loads(line) for line in log.read_text().splitlines()]
            self.assertEqual([row["pid"] for row in rows], [123] * 3 + [456] * 3)
            self.assertEqual([row["event"] for row in rows],
                             ["stdin_close_begin", "stdin_closed", "natural_exit"] * 2)
            for row in (rows[1], rows[4]):
                self.assertEqual(row["deadline_mono_ns"] - row["closed_mono_ns"], 5_000_000_000)

    def test_record_failure_does_not_skip_cleanup_signal(self):
        process = mock.Mock(pid=123)
        process.poll.return_value = None
        log = mock.Mock()
        log.open.side_effect = OSError("diagnostic storage failure")
        with mock.patch("os.killpg") as kill, mock.patch("sys.stderr"):
            DRIVER["stop_process"](process, log)
        kill.assert_called_once_with(123, signal.SIGTERM)
        process.wait.assert_called_once_with(timeout=5)


if __name__ == "__main__":
    unittest.main()
