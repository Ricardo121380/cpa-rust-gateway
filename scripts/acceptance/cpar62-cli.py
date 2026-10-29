#!/usr/bin/env python3
"""Opt-in #62 actual, unmodified CLI driver. Synthetic accounts; loopback only."""
import json
import os
from pathlib import Path
import subprocess
import sys
import queue
import threading
import time
import re
import signal
import hashlib
import tempfile
import argparse
import gzip
import socket
import select
from urllib.parse import urlsplit


CODEX_ROOT = Path("/opt/homebrew/lib/node_modules/@openai/codex")
CODEX_NATIVE = CODEX_ROOT / "vendor/aarch64-apple-darwin/bin/codex"
PI_ROOT = Path("/opt/homebrew/lib/node_modules/@earendil-works/pi-coding-agent")
WORKER_TERMINATING = False


LOOPBACK_PROFILE = """(version 1)
(allow default)
(deny network-outbound)
(deny network-inbound)
(allow network-outbound (remote ip "localhost:*"))
(allow network-inbound (local ip "localhost:*"))
"""


def loopback_port(base):
    target = urlsplit(base)
    if (target.scheme != "http" or target.hostname != "127.0.0.1" or not target.port
            or target.username or target.password or target.path != "/v1"
            or target.query or target.fragment):
        raise ValueError("client base must be the owned HTTP loopback listener")
    return target.port


def client_fence(root, base):
    # Applied once, outside the harness sandbox. Native clients and all their tools
    # inherit this fence, including the second Codex PID used for disk resume.
    port = loopback_port(base)
    profiles = root.parent / "client-profiles"
    profiles.mkdir(exist_ok=True, mode=0o700)
    profile = profiles / (root.name + ".sb")
    profile.write_text('(version 1)\n(allow default)\n(deny network-outbound)\n'
        '(deny network-inbound)\n' +
        f'(allow network-outbound (remote ip "localhost:{port}"))\n' +
        '(deny file-read* (subpath "/Users") (subpath "/Volumes/Asgard/Agentprojects"))\n'
        '(deny file-write*)\n' +
        f'(allow file-write* (subpath {json.dumps(str(root))}) (literal "/dev/null"))\n' +
        '(allow file-read* file-write* (literal "/dev/ptmx") (regex #"^/dev/ttys[0-9]+$"))\n')
    command = ["/usr/bin/sandbox-exec", "-f", str(profile)]
    probe = """import socket,json,errno,os,sys
results=[]
for family,host,port in [(socket.AF_INET,'192.0.2.1',443),(socket.AF_INET6,'2001:db8::1',443),
                         (socket.AF_INET,'127.0.0.1',int(sys.argv[2]))]:
 s=socket.socket(family);s.settimeout(1)
 try:s.connect((host,port));raise RuntimeError('unowned connection permitted')
 except OSError as e:
  results.append({'host':host,'port':port,'errno':e.errno});assert e.errno==errno.EPERM
 finally:s.close()
try:
 fd=os.open(sys.argv[1],os.O_WRONLY);os.close(fd);raise RuntimeError('write escaped temporary directories')
except OSError as e:assert e.errno==errno.EPERM;results.append({'outside_write_errno':e.errno})
try:
 fd=os.open('/Users/huangrui',os.O_RDONLY);os.close(fd);raise RuntimeError('real user directory readable')
except OSError as e:assert e.errno==errno.EPERM;results.append({'real_home_read_errno':e.errno})
print(json.dumps(results))
"""
    # Keep a harmless unrelated listener open. ECONNREFUSED is not isolation proof.
    # The real listener's positive proof is its subsequent HTTP/receiver receipts;
    # a preflight connect would consume the optional single-connection TCP relay.
    with socket.socket() as blocked:
        blocked.bind(("127.0.0.1", 0))
        blocked.listen(1)
        result = subprocess.run(command + ["/usr/bin/python3", "-c", probe,
                                str(profile), str(blocked.getsockname()[1])],
                                cwd=root / "work", capture_output=True, text=True, timeout=5)
    (root / "isolation.json").write_text(json.dumps({"exit": result.returncode,
        "allowed_port": port, "profile": str(profile), "profile_sha256": sha_file(profile),
        "stdout": result.stdout, "stderr": result.stderr}, indent=2) + "\n")
    if result.returncode:
        raise RuntimeError("OS isolation probe failed; CLI was not started")
    return command


def request_client(name, scenario, directory, base):
    """The sandboxed Rust harness asks the top-level runner to start one client.

    Seatbelt cannot be reapplied in an already sandboxed process. Requests stay
    outside case-writable directories and never carry an executable or command.
    """
    control = Path(os.environ["CPAR62_RUN"]) / "client-launches" / f"{name}-{scenario}"
    control.mkdir(mode=0o700)
    temporary = control / "request.tmp"
    temporary.write_text(json.dumps({"name": name, "scenario": scenario,
        "directory": directory, "base": base, "test_key": os.environ["CPAR62_TEST_KEY"]}))
    temporary.rename(control / "request.json")
    deadline = time.monotonic() + 90  # The existing Rust child deadline remains authoritative.
    while not (control / "exit.json").exists():
        if time.monotonic() >= deadline:
            raise TimeoutError("client launch response")
        time.sleep(0.01)
    for filename, stream in (("stdout.log", sys.stdout), ("stderr.log", sys.stderr)):
        stream.write((control / filename).read_text())
    return json.loads((control / "exit.json").read_text())["exit"]


def run_harness(command, root, env, log):
    """Keep the trusted synthetic transport fenced; launch native clients separately."""
    controls = root / "client-launches"
    controls.mkdir(mode=0o700)
    active = None
    handled = set()
    process = subprocess.Popen(command, cwd=root, env=env, stdout=log,
                               stderr=subprocess.STDOUT, start_new_session=True)
    deadline = time.monotonic() + 160
    try:
        while process.poll() is None:
            if time.monotonic() >= deadline:
                raise subprocess.TimeoutExpired(command, 160)
            if active is not None and active[0].poll() is not None:
                worker, control, stdout, stderr = active
                stdout.close()
                stderr.close()
                temporary = control / "exit.tmp"
                temporary.write_text(json.dumps({"exit": worker.returncode}))
                temporary.rename(control / "exit.json")
                active = None
            for request in sorted(controls.glob("*/request.json")):
                if request in handled or active is not None:
                    continue
                value = json.loads(request.read_text())
                name, scenario = value["name"], value["scenario"]
                case = f"{name}-{scenario}"
                if (name not in ("codex", "pi") or scenario not in ("standard", "failure", "cancel", "unqualified")
                        or case == "pi-unqualified" or request.parent.name != case
                        or Path(value["directory"]).resolve() != root / case):
                    raise ValueError("invalid fixed-client launch request")
                loopback_port(value["base"])
                worker_env = dict(env, CPAR62_TEST_KEY=value["test_key"])
                stdout = (request.parent / "stdout.log").open("w")
                stderr = (request.parent / "stderr.log").open("w")
                try:
                    worker = subprocess.Popen(["/usr/bin/python3", str(Path(__file__).resolve()),
                        "client-worker", name, scenario, str(root / case), value["base"]],
                        cwd=root, env=worker_env, stdout=stdout, stderr=stderr, start_new_session=True)
                except BaseException:
                    stdout.close()
                    stderr.close()
                    raise
                active = worker, request.parent, stdout, stderr
                handled.add(request)
            time.sleep(0.01)
        return subprocess.CompletedProcess(command, process.returncode)
    finally:
        if active is not None:
            stop_process(active[0])
            active[2].close()
            active[3].close()
        stop_process(process)


def terminate_worker(signum, frame):
    global WORKER_TERMINATING
    WORKER_TERMINATING = True
    raise SystemExit(128 + signum)


def lifecycle_clock_ns():
    # Python 3.9 on macOS rebases monotonic_ns per process. The external sampler
    # needs the OS clock's shared origin, not that process-relative wrapper.
    return time.clock_gettime_ns(time.CLOCK_MONOTONIC)


def lifecycle_event(path, process, event, **fields):
    if path is not None:
        row = {"event": event, "pid": process.pid, "mono_ns": lifecycle_clock_ns(),
               "clock": "clock_gettime_ns(CLOCK_MONOTONIC)",
               "wall_ns": time.time_ns(), **fields}
        try:
            with path.open("a") as log:
                log.write(json.dumps(row) + "\n")
        except OSError as error:
            # A failed diagnostic must never prevent native-process cleanup.
            print(f"lifecycle record failed: {error}", file=sys.stderr)


def wait_for_eof(process, lifecycle_log=None):
    if lifecycle_log is None:
        process.stdin.close()
        return process.wait(timeout=5)
    lifecycle_event(lifecycle_log, process, "stdin_close_begin")
    process.stdin.close()
    closed = lifecycle_clock_ns()
    deadline = closed + 5_000_000_000
    lifecycle_event(lifecycle_log, process, "stdin_closed", closed_mono_ns=closed,
                    deadline_mono_ns=deadline)
    try:
        # Diagnostic writes consume the existing budget; they cannot restart it.
        remaining = (deadline - lifecycle_clock_ns()) / 1e9
        if remaining <= 0:
            raise subprocess.TimeoutExpired(process.args, 5)
        result = process.wait(timeout=remaining)
    except subprocess.TimeoutExpired:
        lifecycle_event(lifecycle_log, process, "eof_timeout", deadline_mono_ns=deadline)
        raise
    lifecycle_event(lifecycle_log, process, "natural_exit", returncode=result)
    return result


def stop_process(process, lifecycle_log=None):
    def send_signal(value):
        lifecycle_event(lifecycle_log, process, "signal_send_begin", signal=value)
        os.killpg(process.pid, value)
        lifecycle_event(lifecycle_log, process, "signal_sent", signal=value)

    try:
        lifecycle_event(lifecycle_log, process, "cleanup_enter")
        if process.poll() is None:
            # Supervisor termination is failure cleanup, never the five-second
            # natural-exit success observation. Do not race its worker deadline.
            send_signal(signal.SIGKILL if WORKER_TERMINATING else signal.SIGTERM)
            try:
                process.wait(timeout=5)
            except subprocess.TimeoutExpired:
                send_signal(signal.SIGKILL)
                process.wait(timeout=5)
    except SystemExit:
        # SIGTERM may arrive after normal cleanup already began waiting. Reap
        # this native group before allowing the worker's handler to exit.
        if process.poll() is None:
            send_signal(signal.SIGKILL)
        process.wait(timeout=5)
        raise


def sha_file(path):
    digest = hashlib.sha256()
    with Path(path).open("rb") as stream:
        for chunk in iter(lambda: stream.read(1024 * 1024), b""):
            digest.update(chunk)
    return digest.hexdigest()


def observe_client_tcp(root, base):
    """Optional diagnostic hop: record EOF/reset, forward bytes, close on either peer's EOF.

    This observes the CLI write half, not its local read-half state. Direct runs remain the
    cancellation timing oracle; closing this relay is not a direct-listener observation.
    """
    target = urlsplit(base)
    if target.hostname != "127.0.0.1" or target.scheme != "http":
        raise ValueError("TCP observation requires the owned loopback listener")
    listener = socket.socket()
    listener.bind(("127.0.0.1", 0))
    listener.listen(1)
    port = listener.getsockname()[1]

    def forward():
        receipt = {"kind": "diagnostic TCP relay", "bytes": [0, 0]}
        try:
            with listener, listener.accept()[0] as caller, socket.create_connection(
                    (target.hostname, target.port)) as gateway:
                peers = [caller, gateway]
                while True:
                    ready, _, _ = select.select(peers, [], [], 30)
                    if not ready:
                        raise TimeoutError("diagnostic TCP relay idle")
                    for source in ready:
                        index = peers.index(source)
                        receipt["direction"] = "client_to_gateway" if index == 0 else "gateway_to_client"
                        chunk = source.recv(65536)
                        if not chunk:
                            receipt.update(read="EOF", observed_at_ms=time.time_ns() // 1_000_000)
                            return
                        receipt["bytes"][index] += len(chunk)
                        peers[1 - index].sendall(chunk)
        except OSError as error:
            receipt.update(read=type(error).__name__, errno=error.errno,
                           observed_at_ms=time.time_ns() // 1_000_000)
        finally:
            (root / "client-transport.json").write_text(json.dumps(receipt, indent=2) + "\n")

    thread = threading.Thread(target=forward, daemon=True)
    thread.start()
    return f"http://127.0.0.1:{port}{target.path}", thread


def installed_manifest():
    """Freeze install bytes, modes and links; no user config or credential files are read."""
    records = {}
    for package in (CODEX_ROOT, PI_ROOT):
        for path in sorted(package.rglob("*")):
            if path.is_symlink():
                records[str(path)] = {"link": os.readlink(path), "mode": path.lstat().st_mode & 0o777}
            elif path.is_file():
                records[str(path)] = {"sha256": sha_file(path),
                                      "mode": path.stat().st_mode & 0o777}
    for path in (Path("/opt/homebrew/bin/node").resolve(), Path("/opt/homebrew/bin/codex"),
                 Path("/opt/homebrew/bin/pi")):
        records[str(path)] = {"realpath": str(path.resolve()),
                             "sha256": sha_file(path), "mode": path.lstat().st_mode & 0o777,
                             "link": os.readlink(path) if path.is_symlink() else None}
    return records


def c4_readback_matches_presence(row):
    """A present field needs exact capture; an absent field needs verified no capture."""
    c4 = row.get("c4", {})
    presence = row.get("fields", {}).get("client_metadata", {}).get("present")
    if presence is True:
        return c4.get("present") is True and c4.get("exact_raw_readback") is True
    if presence is False:
        return c4.get("present") is False and c4.get("absent_field_no_capture") is True
    return False


def codex_success_checks(root):
    """A required success gate is separate from the historical expected-400 preparation oracle.

    Missing observations fail closed. A future positive CLI scenario must supply every receipt;
    this gate alone does not qualify a new client mode or #61 encrypted retention.
    """
    directory = root / "codex-standard"
    missing = [name for name in ("client.json", "observations.json", "ingress.json", "upstream.json")
               if not (directory / name).exists()]
    receipt = json.loads((directory / "client.json").read_text()) if "client.json" not in missing else {"exit": None, "stdout": ""}
    observations = json.loads((directory / "observations.json").read_text()) if "observations.json" not in missing else {}
    ingress = [row for row in json.loads((directory / "ingress.json").read_text()) if not row["probe"]] if "ingress.json" not in missing else []
    upstream = json.loads((directory / "upstream.json").read_text()) if "upstream.json" not in missing else []
    events = [json.loads(line) for line in receipt["stdout"].splitlines() if line.strip()]
    history = upstream[-1].get("input", []) if upstream else []
    history = [row for row in history if isinstance(row, dict)] if isinstance(history, list) else []
    calls = [row for row in history if isinstance(row, dict) and row.get("type") == "function_call"]
    results = [row for row in history if isinstance(row, dict) and row.get("type") == "function_call_output"]
    correlated = len(calls) == 2 and len(results) == 2
    if correlated:
        call_ids = [row.get("call_id") for row in calls]
        correlated = len(set(call_ids)) == 2 and all(call_ids) and all(
            sum(result.get("call_id") == call_id for result in results) == 1
            and history.index(calls[index]) < next(
                position for position, result in enumerate(history)
                if result.get("type") == "function_call_output" and result.get("call_id") == call_id)
            for index, call_id in enumerate(call_ids))
        verified = observations.get("tool_loop") or {}
        correlated = correlated and verified.get("pass") is True \
            and len(verified.get("ordered_tools", [])) == 2
        for call, expected in zip(calls, verified.get("ordered_tools", [])):
            correlated = correlated and call.get("name") == expected["name"] \
                and "namespace" not in call and json.loads(call["arguments"]) == expected["arguments"]
            result = next(row for row in results if row["call_id"] == call["call_id"])
            correlated = correlated and result.get("output") == expected["full_result"] \
                and result.get("id") == expected["result_id"] and "namespace" not in result and "name" not in result
    accounting = observations.get("accounting", {})
    joined = observations.get("correspondence", [])
    public = observations.get("public", [])
    checks = {
        "cli_exit_zero": receipt["exit"] == 0,
        "answer_tool_task_and_follow_up": sum(row.get("method") == "turn/completed"
            and row.get("params", {}).get("turn", {}).get("status") == "completed" for row in events) == 3
            and receipt.get("turn_outcomes") == ["completed"] * 3
            and not any(row.get("type") in ("turn.failed", "error") or row.get("method") == "error"
                        for row in events),
        "five_incremental_public_responses": len(ingress) == 5
            and all(row["status"] == 200 and row["chunks"] > 2
                    and row.get("wire_truncated") is False for row in ingress)
            # Codex closes its stream at the complete response.completed record. HTTP EOF
            # polling is a separate observation, not the Responses semantic completion signal.
            and len(public) == 5 and all(row.get("complete_terminal") is True
                and row["completed"] == 1 and row["failed"] == 0 for row in public),
        "independent_receives_and_exact_accounting": len(upstream) == 5
            and all(accounting.get(name) == 5 for name in ("client_requests", "attempts", "usage", "ledger"))
            and len(joined) == 5 and all(len({row[key] for row in joined}) == 5
                for key in ("request_id", "attempt_id", "response_id", "receiver_ordinal", "usage_source_event_id"))
            and all(row["ledger_rows"] == 1 and row["usage_source_event_id"]
                and row["usage"]["input_tokens"] == 20 and row["usage"]["output_tokens"] == 7
                and row["outcome"] == "Succeeded" and c4_readback_matches_presence(row) for row in joined),
        "two_correlated_tool_results": correlated,
        "actual_tool_file_result": (directory / "work/result.txt").exists()
            and (directory / "work/result.txt").read_text() == "42\n",
    }
    return {"status": "PASS" if all(checks.values()) and not missing else "FAIL", "checks": checks,
            "missing_receipts": missing}


def run_qualification(output, require_prompt_release=False, require_codex_success=False,
                      observe_tcp=False, case=None, record_codex_lifecycle=False):
    if sys.platform != "darwin":
        raise RuntimeError("this fixed-client runner requires macOS Seatbelt")
    root = Path(output).resolve()
    if not root.is_relative_to(Path(tempfile.gettempdir()).resolve()):
        raise ValueError("output must be a new directory beneath the OS temporary directory")
    root.mkdir(mode=0o700)
    repository = Path(__file__).resolve().parents[2]
    before = installed_manifest()
    (root / "installed-files.json.gz").write_bytes(gzip.compress(json.dumps(before, sort_keys=True).encode(), mtime=0))
    build = subprocess.run(["cargo", "test", "--locked", "-p", "gateway", "--bin", "gateway",
                            "actual_cli_public_build_qualification", "--no-run", "--message-format=json"],
                           cwd=repository, capture_output=True, text=True, timeout=300)
    (root / "build.log").write_text(build.stdout + build.stderr)
    if build.returncode:
        raise RuntimeError("qualification binary build failed; see build.log")
    binaries = [row["executable"] for line in build.stdout.splitlines()
                if (row := json.loads(line)).get("reason") == "compiler-artifact"
                and row.get("executable") and row.get("profile", {}).get("test")]
    if len(binaries) != 1:
        raise RuntimeError("expected one exact gateway test executable")
    binary = Path(binaries[0]).resolve()
    profile = root / "isolated.sb"
    profile.write_text(LOOPBACK_PROFILE +
        '\n(deny file-read* (subpath "/Users") (subpath "/Volumes/Asgard/Agentprojects"))\n' +
        f'(allow file-read* (literal {json.dumps(str(binary))}) (literal {json.dumps(str(Path(__file__).resolve()))}))\n' +
        '(deny file-write*)\n' +
        f'(allow file-write* (subpath {json.dumps(str(Path(tempfile.gettempdir()).resolve()))}) (literal "/dev/null"))\n' +
        # Native exec_command's tty uses these kernel devices, never persistent user files.
        '(allow file-read* file-write* (literal "/dev/ptmx") (regex #"^/dev/ttys[0-9]+$"))\n')
    probe_home = root / "identity-home"
    probe_home.mkdir()
    env = {"PATH": "/opt/homebrew/bin:/usr/bin:/bin:/usr/sbin:/sbin", "HOME": str(probe_home),
           "CODEX_HOME": str(probe_home), "PI_CODING_AGENT_DIR": str(probe_home),
           "TMPDIR": str(Path(tempfile.gettempdir()).resolve()),
           "PI_OFFLINE": "1", "PI_TELEMETRY": "0", "TERM": "dumb"}
    identity_profile = root / "identity.sb"
    identity_profile.write_text(profile.read_text().replace(
        '(allow network-outbound (remote ip "localhost:*"))\n', '').replace(
        '(allow network-inbound (local ip "localhost:*"))\n', ''))
    versions = {}
    for name, command, expected in [
        ("codex", ["/opt/homebrew/bin/codex", "--version"], "codex-cli 0.161.0"),
        ("codex-native", [str(CODEX_NATIVE), "--version"], "codex-cli 0.161.0"),
        ("pi-shell", ["/opt/homebrew/bin/pi", "--version"], "0.84.3"),
        ("pi-declared-bin", ["/opt/homebrew/bin/node", str(PI_ROOT / "dist/bundle/cli.js"), "--version"], "0.84.3"),
        ("node", ["/opt/homebrew/bin/node", "--version"], "v26.8.2"),
    ]:
        result = subprocess.run(["/usr/bin/sandbox-exec", "-f", str(identity_profile), *command],
                                cwd=root, env=env, capture_output=True, text=True, timeout=20)
        versions[name] = {"command": command, "exit": result.returncode,
                          "stdout": result.stdout, "stderr": result.stderr}
        if result.returncode or result.stdout.strip() != expected:
            raise RuntimeError(f"{name} identity drift; fixed-client qualification stopped")
    packages = {}
    for path in PI_ROOT.rglob("package.json"):
        value = json.loads(path.read_text())
        if value.get("name") and value.get("version"):
            packages[str(path)] = {"name": value["name"], "version": value["version"]}
    identity = {"versions": versions, "packages": packages,
        "node": str(Path("/opt/homebrew/bin/node").resolve()),
        "codex_actual_native": str(CODEX_NATIVE),
        "codex_actual_native_sha256": sha_file(CODEX_NATIVE),
        "pi_actual_entry": str(Path("/opt/homebrew/bin/pi").resolve()),
        "pi_declared_bin": json.loads((PI_ROOT / "package.json").read_text())["bin"],
        "only_my_pi": {"link": os.readlink("/Users/huangrui/.local/bin/pi"),
                       "realpath": str(Path("/Users/huangrui/.local/bin/pi").resolve()), "executed": False},
        "install_manifest_sha256": hashlib.sha256((root / "installed-files.json.gz").read_bytes()).hexdigest(),
        "source_head": subprocess.check_output(["git", "rev-parse", "HEAD"], cwd=repository, text=True).strip(),
        "test_binary_sha256": sha_file(binary),
        "runner_sha256": sha_file(Path(__file__).resolve()),
        "manifests": {name: sha_file(repository / name) for name in
            ("Cargo.toml", "Cargo.lock", "apps/gateway/Cargo.toml", "rust-toolchain.toml")}}
    (root / "client-identity.json").write_text(json.dumps(identity, indent=2) + "\n")
    env["CPAR62_RUN"] = str(root)
    if case:
        env["CPAR62_CASE"] = case
    if require_prompt_release:
        env["CPAR62_REQUIRE_PROMPT_RELEASE"] = "1"
    if observe_tcp:
        env["CPAR62_OBSERVE_CLIENT_TCP"] = "1"
    if record_codex_lifecycle:
        env["CPAR62_RECORD_CODEX_LIFECYCLE"] = "1"
    command = ["/usr/bin/sandbox-exec", "-f", str(profile), str(binary),
               "actual_cli_public_build_qualification", "--ignored", "--nocapture"]
    with (root / "qualification.log").open("w") as log:
        result = run_harness(command, root, env, log)
    unchanged = before == installed_manifest()
    cancellations = {}
    for name in ("pi", "codex"):
        cancel_path = root / f"{name}-cancel/cancel-diagnostic.json"
        cancellations[name] = json.loads(cancel_path.read_text()) if cancel_path.exists() else None
    codex_gate = codex_success_checks(root)
    (root / "run.json").write_text(json.dumps({"command": command, "exit": result.returncode,
        "runner_status": "FAIL" if result.returncode or not unchanged
            or require_codex_success and codex_gate["status"] != "PASS" else "PASS",
        "require_prompt_release": require_prompt_release, "cancellations": cancellations,
        "tcp_observer": observe_tcp,
        "codex_lifecycle_recording": record_codex_lifecycle,
        "selected_case": case,
        "require_codex_success": require_codex_success, "codex_success_gate": codex_gate,
        "installs_unchanged": unchanged, "claim": "fixed-version native clients, local controlled only; #62 remains open and fixed Build activation blocked"}, indent=2) + "\n")
    if result.returncode or not unchanged:
        raise RuntimeError("qualification failed or installed bytes drifted; see receipts")
    if require_codex_success and codex_gate["status"] != "PASS":
        raise RuntimeError("Codex success gate FAILED; expected-400 preparation is not compatibility; see run.json")
    print(f"Actual-client oracles PASS; Codex success gate {codex_gate['status']}; separate cancellation observations retained; #62 OPEN/BLOCKED. Receipts: {root}")


def codex_app_server(root, command, env, scenario, prompt):
    """Drive the fixed native CLI's stdio protocol, including a disk resume in a new PID."""
    output, errors, outcomes, commands, pids, exits = [], [], [], [], [], []
    process = None
    readers = []
    sent = []
    messages, pending = queue.Queue(), []
    lifecycle_log = (root.parent / (root.name + ".lifecycle.jsonl")
                     if os.environ.get("CPAR62_RECORD_CODEX_LIFECYCLE") else None)

    def launch():
        nonlocal process, readers, messages, pending
        process = subprocess.Popen(command, env=env, cwd=root / "work", stdin=subprocess.PIPE,
                                   stdout=subprocess.PIPE, stderr=subprocess.PIPE,
                                   text=True, start_new_session=True)
        pids.append(process.pid)
        lifecycle_event(lifecycle_log, process, "launched", launch_index=len(pids))
        commands.append(command)
        messages, pending = queue.Queue(), []

        def read_output():
            for line in process.stdout:
                output.append(line)
                with (root / "rpc-output.jsonl").open("a") as log:
                    log.write(line)
                try:
                    messages.put(json.loads(line))
                except ValueError as error:
                    messages.put(error)
            messages.put(None)

        readers = [threading.Thread(target=read_output, daemon=True),
                   threading.Thread(target=lambda: errors.extend(process.stderr), daemon=True)]
        for reader in readers:
            reader.start()

    def send(method, params, identifier=None):
        message = {"method": method, "params": params}
        if identifier is not None:
            message["id"] = identifier
        sent.append({"pid": process.pid, "message": message})
        (root / "rpc-input.json").write_text(json.dumps(sent, indent=2) + "\n")
        process.stdin.write(json.dumps(message) + "\n")
        process.stdin.flush()

    def receive(predicate):
        deadline = time.monotonic() + 20
        while True:
            for index, event in enumerate(pending):
                if predicate(event):
                    return pending.pop(index)
            event = messages.get(timeout=max(0.01, deadline - time.monotonic()))
            if event is None:
                raise RuntimeError("Codex app-server exited before the expected RPC event")
            if isinstance(event, Exception):
                raise event
            pending.append(event)

    def rpc(identifier, method, params):
        lifecycle_event(lifecycle_log, process, "rpc_begin", method=method, identifier=identifier)
        send(method, params, identifier)
        result = receive(lambda event: event.get("id") == identifier)
        lifecycle_event(lifecycle_log, process, "rpc_return", method=method, identifier=identifier)
        if "error" in result:
            raise RuntimeError(f"Codex {method} rejected: {result['error']}")
        return result["result"]

    def initialize():
        rpc(1, "initialize", {"clientInfo": {"name": "cpar62_controlled",
            "title": "CPA-Rust controlled acceptance", "version": "1"}, "capabilities": None})
        send("initialized", {})

    def finish_process():
        # EOF is graceful session shutdown, used only after turn/release observations.
        try:
            exits.append(wait_for_eof(process, lifecycle_log))
        finally:
            stop_process(process, lifecycle_log)
            for reader in readers:
                reader.join(timeout=2)

    def turn(identifier, thread, question):
        result = rpc(identifier, "turn/start", {"threadId": thread, "turnTrigger": "exec",
            "sandboxPolicy": {"type": "externalSandbox", "networkAccess": "restricted"},
            "input": [{"type": "text", "text": question, "text_elements": []}]})
        turn_id = result["turn"]["id"]
        if scenario == "cancel":
            receive(lambda event: event.get("method") == "item/agentMessage/delta"
                    and event.get("params", {}).get("turnId") == turn_id
                    and bool(event["params"].get("delta")))
            delta_at_ms = time.time_ns() // 1_000_000
            (root / "cancel-ready").write_text("observed actual Codex text delta\n")
            limit = time.monotonic() + 5
            while not (root / "cancel-proceed").exists():
                if time.monotonic() > limit:
                    raise TimeoutError("serving lease cancellation barrier")
                time.sleep(0.01)
            abort_sent_at_ms = time.time_ns() // 1_000_000
            rpc(identifier + 1, "turn/interrupt", {"threadId": thread, "turnId": turn_id})
        terminal = receive(lambda event: event.get("method") == "turn/completed"
            and event.get("params", {}).get("threadId") == thread
            and event["params"]["turn"]["id"] == turn_id)
        status = terminal["params"]["turn"]["status"]
        outcomes.append(status)
        if scenario == "cancel":
            if status != "interrupted":
                raise RuntimeError(f"Codex interrupt ended as {status}")
            (root / "abort-complete").write_text(json.dumps({"rpc_alive": process.poll() is None,
                "pid": process.pid, "delta_at_ms": delta_at_ms, "abort_sent_at_ms": abort_sent_at_ms,
                "rpc_aborted_at_ms": time.time_ns() // 1_000_000}) + "\n")
            limit = time.monotonic() + 25
            while not (root / "cancel-observed").exists():
                if process.poll() is not None:
                    raise RuntimeError("Codex exited during cancellation observation")
                if time.monotonic() > limit:
                    raise TimeoutError("live Codex cancellation observation barrier")
                time.sleep(0.01)
            alive = {"rpc_alive": process.poll() is None, "pid": process.pid,
                     "observed_at_ms": time.time_ns() // 1_000_000}
            (root / "cancel-client-alive").write_text(json.dumps(alive) + "\n")
            if not alive["rpc_alive"]:
                raise RuntimeError("Codex exited before cancellation liveness proof")
        return status

    driver_error = None
    try:
        launch()
        initialize()
        thread = rpc(2, "thread/start", {"model": "grok-4.5", "modelProvider": "cpar62",
            "cwd": str(root / "work"), "approvalPolicy": "never", "sandbox": "workspace-write",
            "ephemeral": False})["thread"]["id"]
        turn(3, thread, prompt if scenario == "standard" else "Report progress.")
        if scenario == "standard" and outcomes == ["completed"]:
            turn(5, thread, "What value did the two tools produce, and how was it derived?")
            finish_process()
            launch()
            initialize()
            resumed = rpc(2, "thread/resume", {"threadId": thread})
            if resumed["thread"]["id"] != thread:
                raise RuntimeError("Codex resumed a different thread")
            turn(3, thread, "Using our saved history, confirm the seed, increment and final value.")
        finish_process()
    except Exception as error:
        driver_error = f"{type(error).__name__}: {error}"
    finally:
        cleanup_at_ms = time.time_ns() // 1_000_000
        if process is not None:
            stop_process(process, lifecycle_log)
            for reader in readers:
                reader.join(timeout=2)
    return {"command": command, "commands": commands, "pids": pids, "process_exits": exits,
        "exit": 0 if exits and all(value == 0 for value in exits) and not driver_error else 1,
        "turn_outcomes": outcomes, "driver_error": driver_error,
        "cleanup_started_at_ms": cleanup_at_ms, "stdout": "".join(output), "stderr": "".join(errors)}


def client(name, scenario, directory, base):
    root = Path(directory).resolve(strict=True)
    observer = None
    if name == "pi" and scenario == "cancel" and os.environ.get("CPAR62_OBSERVE_CLIENT_TCP"):
        base, observer = observe_client_tcp(root, base)
    for item in ("home", "codex", "agent", "work", "tmp"):
        (root / item).mkdir(mode=0o700)
    (root / "work/seed.txt").write_text("41\n")
    env = {
        "PATH": "/opt/homebrew/bin:/usr/bin:/bin:/usr/sbin:/sbin",
        "HOME": str(root / "home"),
        "CODEX_HOME": str(root / "codex"),
        "PI_CODING_AGENT_DIR": str(root / "agent"),
        "PI_OFFLINE": "1", "PI_TELEMETRY": "0",
        # Route the owned HTTP endpoint directly even when macOS has a system
        # proxy. The exact-port OS fence still rejects every other destination.
        "NO_PROXY": "127.0.0.1",
        "TMPDIR": str(root / "tmp"), "TERM": "dumb",
        "CPAR62_TEST_KEY": os.environ["CPAR62_TEST_KEY"],
        "NODE_DEBUG": "esm",
    }
    prompt = "Read seed.txt using a tool. Then use a second related tool to add one to its value and save result.txt. Report the result."
    if name == "codex":
        (root / "codex/config.toml").write_text(
            'model = "grok-4.5"\nmodel_provider = "cpar62"\n'
            '[model_providers.cpar62]\nname = "CPAR controlled Build"\n'
            f'base_url = {json.dumps(base)}\n'
            'env_key = "CPAR62_TEST_KEY"\nwire_api = "responses"\n'
            'requires_openai_auth = false\n'
            'request_max_retries = 0\nstream_max_retries = 0\n'
        )
        command = (["/opt/homebrew/bin/codex", "exec", "--skip-git-repo-check",
                    "--json", "--color", "never", "--sandbox", "workspace-write", prompt]
                   if scenario == "unqualified" else
                   [str(CODEX_NATIVE), "app-server", "--listen", "stdio://"])
    elif name == "pi":
        (root / "agent/models.json").write_text(json.dumps({"providers": {"cpar62": {
            "baseUrl": base, "api": "openai-responses", "apiKey": env["CPAR62_TEST_KEY"],
            "models": [{"id": "grok-4.5", "reasoning": True}],
        }}}))
        command = ["/opt/homebrew/bin/pi", "--offline", "--no-approve", "--no-extensions",
                   "--no-skills", "--no-prompt-templates", "--no-themes", "--no-context-files",
                   "--provider", "cpar62", "--model", "grok-4.5", "--mode", "rpc"]
    else:
        raise ValueError("unknown client")
    command = client_fence(root, base) + command
    if name == "codex" and scenario != "unqualified":
        receipt = codex_app_server(root, command, env, scenario, prompt)
    elif name == "codex":
        process = subprocess.Popen(command, env=env, cwd=root / "work", stdin=subprocess.DEVNULL,
                                   stdout=subprocess.PIPE, stderr=subprocess.PIPE,
                                   text=True, start_new_session=True)
        try:
            output, errors = process.communicate(timeout=65)
            receipt = {"command": command, "exit": process.returncode,
                       "stdout": output, "stderr": errors}
        except subprocess.TimeoutExpired as error:
            # communicate keeps partial bytes on timeout; do not lose the RED's
            # output merely because the process never reached natural exit.
            receipt = {"command": command, "exit": 1, "driver_error": str(error),
                       "stdout": (error.output or b"").decode("utf-8", errors="replace"),
                       "stderr": (error.stderr or b"").decode("utf-8", errors="replace")}
        finally:
            stop_process(process)
    else:
        process = subprocess.Popen(command, env=env, cwd=root / "work", stdin=subprocess.PIPE,
                                   stdout=subprocess.PIPE, stderr=subprocess.PIPE,
                                   text=True, start_new_session=True)
        messages = queue.Queue()
        output, errors, outcomes = [], [], []

        def read_output():
            for line in process.stdout:
                output.append(line)
                messages.put(json.loads(line))
            messages.put(None)

        def read_errors():
            errors.extend(process.stderr)

        readers = [threading.Thread(target=read_output, daemon=True),
                   threading.Thread(target=read_errors, daemon=True)]
        for reader in readers:
            reader.start()
        abort_sent = False
        delta_at_ms = None
        abort_sent_at_ms = None
        try:
            questions = (["Tell me you are ready to inspect seed.txt.", prompt,
                          "What value did the two tools produce, and how was it derived?"]
                         if scenario == "standard" else ["Report progress."])
            for question in questions:
                process.stdin.write(json.dumps({"type": "prompt", "message": question}) + "\n")
                process.stdin.flush()
                deadline = time.monotonic() + 20
                while True:
                    event = messages.get(timeout=max(0.01, deadline - time.monotonic()))
                    if event is None:
                        raise RuntimeError("Pi RPC exited before agent_end")
                    delta = event.get("assistantMessageEvent", {})
                    if scenario == "cancel" and not abort_sent and delta.get("type") == "text_delta":
                        delta_at_ms = time.time_ns() // 1_000_000
                        (root / "cancel-ready").write_text("observed actual CLI text delta\n")
                        limit = time.monotonic() + 5
                        while not (root / "cancel-proceed").exists():
                            if time.monotonic() > limit:
                                raise TimeoutError("serving lease cancellation barrier")
                            time.sleep(0.01)
                        abort_sent_at_ms = time.time_ns() // 1_000_000
                        process.stdin.write('{"type":"abort"}\n')
                        process.stdin.flush()
                        abort_sent = True
                    if event.get("type") == "agent_end":
                        assistant = [m for m in event.get("messages", []) if m.get("role") == "assistant"]
                        stop = assistant[-1].get("stopReason") if assistant else "missing"
                        outcomes.append(stop)
                        break
                if stop in ("error", "aborted", "missing"):
                    if scenario == "cancel":
                        (root / "abort-complete").write_text(json.dumps({
                            "rpc_alive": process.poll() is None, "pid": process.pid,
                            "delta_at_ms": delta_at_ms, "abort_sent_at_ms": abort_sent_at_ms,
                            "rpc_aborted_at_ms": time.time_ns() // 1_000_000}) + "\n")
                        limit = time.monotonic() + 25
                        while not (root / "cancel-observed").exists():
                            if process.poll() is not None:
                                raise RuntimeError("Pi RPC exited during cancellation observation")
                            if time.monotonic() > limit:
                                raise TimeoutError("live CLI cancellation observation barrier")
                            time.sleep(0.01)
                        alive = {"rpc_alive": process.poll() is None, "pid": process.pid,
                                 "observed_at_ms": time.time_ns() // 1_000_000}
                        (root / "cancel-client-alive").write_text(json.dumps(alive) + "\n")
                        if not alive["rpc_alive"]:
                            raise RuntimeError("Pi RPC exited before final cancellation liveness proof")
                    break
        finally:
            cleanup_at_ms = time.time_ns() // 1_000_000
            stop_process(process)
            if observer:
                observer.join(timeout=2)
            for reader in readers:
                reader.join(timeout=2)
        receipt = {"command": command, "shutdown_exit": process.returncode, "turn_outcomes": outcomes,
                   "cleanup_started_at_ms": cleanup_at_ms,
                   "stdout": "".join(output), "stderr": "".join(errors)}
    modules = sorted(set(re.findall(r"file:///opt/homebrew/[^\s'\"<>)]*", receipt["stderr"])))
    (root / "loaded-esm.json").write_text(json.dumps(modules, indent=2) + "\n")
    stderr = receipt["stderr"]
    (root / "client.stderr.log").write_text(stderr)
    receipt["stderr_sha256"] = hashlib.sha256(stderr.encode()).hexdigest()
    receipt["stderr_bytes"] = len(stderr.encode())
    receipt["stderr"] = "\n".join(line for line in stderr.splitlines()
        if line.startswith(("WARNING:", "Error:", "Reading additional", "Traceback")))
    (root / "client.json").write_text(json.dumps(receipt, indent=2) + "\n")
    if receipt.get("driver_error"):
        raise RuntimeError(receipt["driver_error"])


if __name__ == "__main__":
    if len(sys.argv) == 6 and sys.argv[1] == "client":
        sys.exit(request_client(*sys.argv[2:]))
    elif len(sys.argv) == 6 and sys.argv[1] == "client-worker":
        # Let the existing per-client finally blocks reap native process groups
        # when the top-level harness deadline or interruption stops this worker.
        signal.signal(signal.SIGTERM, terminate_worker)
        client(*sys.argv[2:])
    else:
        parser = argparse.ArgumentParser(description=__doc__)
        parser.add_argument("--output", required=True, help="new absolute directory beneath the OS temporary directory")
        parser.add_argument("--require-prompt-release", action="store_true",
                            help="also require the one-second diagnostic probe; this is not a product SLA")
        parser.add_argument("--require-codex-success", action="store_true",
                            help="fail unless actual Codex completes the answer, two tool cycles and follow-up; expected HTTP400 is not success")
        parser.add_argument("--observe-client-tcp", action="store_true",
                            help="diagnostic TCP hop for Pi EOF/reset observation; direct runs remain the timing oracle")
        parser.add_argument("--record-codex-lifecycle", action="store_true",
                            help="diagnostic PID/EOF/RPC/cleanup timestamps; sampling is external and never extends deadlines")
        parser.add_argument("--case", choices=("codex-unqualified", "codex-standard", "codex-failure", "codex-cancel",
                                              "pi-standard", "pi-failure", "pi-cancel"),
                            help="one diagnostic scenario; strict Codex success still requires all six normal-path receipts")
        args = parser.parse_args()
        run_qualification(args.output, args.require_prompt_release, args.require_codex_success,
                          args.observe_client_tcp, args.case, args.record_codex_lifecycle)
