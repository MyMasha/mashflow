"""Integration tests for bridge.py — the real server is spawned on a free port.

Run: python -m unittest discover -s tests -p "test_*.py" -v
"""

import json
import os
import shutil
import socket
import subprocess
import sys
import tempfile
import time
import unittest
import urllib.error
import urllib.request
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
BRIDGE = ROOT / "bridge" / "bridge.py"
APP = ROOT / "app"
if str(ROOT / "bridge") not in sys.path:
    sys.path.insert(0, str(ROOT / "bridge"))
import bridge


def free_port() -> int:
    with socket.socket() as s:
        s.bind(("127.0.0.1", 0))
        return s.getsockname()[1]


def http(url: str, method: str = "GET", body=None, headers=None, timeout: float = 20.0):
    data = None
    hdrs = dict(headers or {})
    if body is not None:
        data = json.dumps(body).encode("utf-8")
        hdrs["Content-Type"] = "application/json"
    req = urllib.request.Request(url, data=data, headers=hdrs, method=method)
    try:
        with urllib.request.urlopen(req, timeout=timeout) as res:
            raw = res.read()
            ctype = res.headers.get("Content-Type", "")
            if "application/json" in ctype:
                return res.status, json.loads(raw.decode("utf-8")), ctype
            return res.status, raw, ctype
    except urllib.error.HTTPError as err:
        ctype = err.headers.get("Content-Type", "")
        try:
            raw = err.read()
        finally:
            err.close()
        try:
            return err.code, json.loads(raw.decode("utf-8")), ctype
        except Exception:
            return err.code, raw, ctype


class BridgeTest(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.tmp = Path(tempfile.mkdtemp(prefix="mashflow-bridge-test-"))
        cls.conv_id = "11111111-2222-3333-4444-555555555555"
        conv = cls.tmp / "dev_conversations" / cls.conv_id
        (conv / "events").mkdir(parents=True)
        workspace = cls.tmp / "workspace"
        workspace.mkdir()
        (workspace / "hello.txt").write_text("bonjour le monde\n", encoding="utf-8")
        (workspace / "sub").mkdir()
        (workspace / "sub" / "deep.md").write_text("# deep\n", encoding="utf-8")
        (conv / "meta.json").write_text(
            json.dumps(
                {
                    "title": "Conversation de test",
                    "created_at": "2026-11-04T10:00:00",
                    "updated_at": "2026-11-04T10:05:00",
                    "execution_status": "finished",
                    "llm_model": "deepseek-chat",
                    "workspace": {"working_dir": str(workspace), "kind": "local"},
                    "usage": {"input_tokens": 120, "output_tokens": 340, "total_tokens": 460},
                }
            ),
            encoding="utf-8",
        )
        events = [
            {"kind": "MessageEvent", "source": "user", "llm_message": {"role": "user", "content": [{"type": "text", "text": "salut"}]}},
            {
                "kind": "ActionEvent",
                "source": "agent",
                "tool_name": "terminal",
                "tool_call_id": "call_1",
                "action": {"kind": "TerminalAction", "command": "ls -la"},
                "tool_call": {"id": "call_1", "name": "terminal", "arguments": '{"command":"ls -la"}'},
            },
            {
                "kind": "ObservationEvent",
                "source": "environment",
                "tool_name": "terminal",
                "tool_call_id": "call_1",
                "observation": {"kind": "TerminalObservation", "content": [{"type": "text", "text": "total 0"}], "is_error": False},
                "action_id": "action_1",
            },
            {"kind": "MessageEvent", "source": "agent", "llm_message": {"role": "assistant", "content": [{"type": "text", "text": "tout va bien"}]}},
        ]
        for i, ev in enumerate(events):
            (conv / "events" / f"event-{i:05d}-{i}.json").write_text(json.dumps(ev), encoding="utf-8")

        cls.port = free_port()
        env = dict(os.environ)
        env["MASHFLOW_DATA_DIR"] = str(cls.tmp)
        cls.proc = subprocess.Popen(
            [sys.executable, str(BRIDGE), "--no-auth", "--port", str(cls.port), "--host", "127.0.0.1"],
            env=env,
            stdout=subprocess.PIPE,
            stderr=subprocess.PIPE,
            text=True,
        )
        cls.base = f"http://127.0.0.1:{cls.port}"
        deadline = time.time() + 25
        while time.time() < deadline:
            try:
                status, payload, _ = http(f"{cls.base}/api/health", timeout=2)
                if status == 200:
                    break
            except Exception:
                time.sleep(0.25)
        else:  # pragma: no cover
            out, err = cls.proc.communicate(timeout=5)
            raise RuntimeError(f"bridge did not start\n{out}\n{err}")

    @classmethod
    def tearDownClass(cls):
        cls.proc.terminate()
        try:
            cls.proc.communicate(timeout=10)
        except subprocess.TimeoutExpired:  # pragma: no cover
            cls.proc.kill()
        shutil.rmtree(cls.tmp, ignore_errors=True)

    # ------------------------------------------------------------------ tests
    def test_health(self):
        status, payload, _ = http(f"{self.base}/api/health")
        self.assertEqual(status, 200)
        self.assertEqual(payload["app"], "mashflow-bridge")
        self.assertTrue(payload["ok"])
        self.assertIn("screen", payload)
        self.assertEqual(payload["auth"], False)

    def test_pc_status(self):
        status, payload, _ = http(f"{self.base}/api/pc/status")
        self.assertEqual(status, 200)
        self.assertIn("window", payload)
        self.assertIn("app_running", payload)

    def test_conversations_list(self):
        status, payload, _ = http(f"{self.base}/api/conversations")
        self.assertEqual(status, 200)
        self.assertTrue(isinstance(payload, list))
        ids = [c["id"] for c in payload]
        self.assertIn(self.conv_id, ids)
        conv = next(c for c in payload if c["id"] == self.conv_id)
        self.assertEqual(conv["meta"]["title"], "Conversation de test")
        self.assertEqual(conv["events"], 4)

    def test_events_tail_and_incremental(self):
        status, payload, _ = http(f"{self.base}/api/conversations/{self.conv_id}/events?tail=1&limit=2")
        self.assertEqual(status, 200)
        self.assertEqual(payload["total"], 4)
        self.assertEqual(payload["start"], 2)
        self.assertEqual(len(payload["events"]), 2)
        self.assertEqual(payload["events"][0]["kind"], "ObservationEvent")

        status, payload, _ = http(f"{self.base}/api/conversations/{self.conv_id}/events?since=0&limit=10")
        self.assertEqual(len(payload["events"]), 4)
        self.assertEqual(payload["events"][0]["llm_message"]["content"][0]["text"], "salut")

        status, payload, _ = http(f"{self.base}/api/conversations/{self.conv_id}/events?since=4&limit=10")
        self.assertEqual(payload["events"], [])

    def test_events_unknown_conversation_is_empty_not_error(self):
        status, payload, _ = http(f"{self.base}/api/conversations/does-not-exist/events?since=0")
        self.assertEqual(status, 200)
        # safe_id strips the dashes? no: dashes survive -> folder does not exist
        self.assertEqual(payload.get("total", 0), 0)

    def test_files_endpoints(self):
        status, payload, _ = http(f"{self.base}/api/conversations/{self.conv_id}/files?path=")
        self.assertEqual(status, 200)
        names = [e["name"] for e in payload["entries"]]
        self.assertIn("hello.txt", names)
        self.assertIn("sub", names)

        status, payload, _ = http(f"{self.base}/api/conversations/{self.conv_id}/file?path=hello.txt")
        self.assertEqual(status, 200)
        self.assertIn("bonjour", payload["content"])

    def test_path_traversal_is_refused(self):
        status, payload, _ = http(f"{self.base}/api/conversations/{self.conv_id}/file?path=../../../etc/passwd")
        self.assertIn(status, (403, 404))

    def test_pin_and_archive_toggle_meta(self):
        status, payload, _ = http(f"{self.base}/api/conversations/{self.conv_id}/pin", method="POST", body={})
        self.assertEqual(status, 200)
        self.assertTrue(payload["meta"]["pinned"])
        status, payload, _ = http(f"{self.base}/api/conversations/{self.conv_id}/pin", method="POST", body={})
        self.assertFalse(payload["meta"]["pinned"])

    def test_config_snapshot(self):
        status, payload, _ = http(f"{self.base}/api/config")
        self.assertEqual(status, 200)
        self.assertIn("skills", payload)
        self.assertTrue(isinstance(payload["skills"], list))

    def test_screen_frame_is_jpeg(self):
        status, payload, ctype = http(f"{self.base}/api/screen/frame.jpg?q=40&s=30")
        if sys.platform != "win32":
            self.assertEqual(status, 501)
            return
        self.assertEqual(status, 200)
        self.assertIn("image/jpeg", ctype)
        self.assertGreater(len(payload), 1000)
        self.assertEqual(payload[:2], b"\xff\xd8", "JPEG SOI marker")

    def test_static_app_is_served(self):
        status, payload, ctype = http(f"{self.base}/")
        self.assertEqual(status, 200)
        self.assertIn(b"MashFlow", payload)
        self.assertIn("text/html", ctype)

        status, payload, ctype = http(f"{self.base}/css/tokens.css")
        self.assertEqual(status, 200)
        self.assertIn(b"--primary", payload)

        status, payload, ctype = http(f"{self.base}/js/main.js")
        self.assertEqual(status, 200)
        self.assertIn("javascript", ctype)

        status, payload, ctype = http(f"{self.base}/manifest.webmanifest")
        self.assertEqual(status, 200)
        self.assertIn("manifest", ctype)

    def test_static_traversal_blocked(self):
        status, _, _ = http(f"{self.base}/../bridge/bridge.py")
        self.assertIn(status, (403, 404))

    def test_unknown_api_route(self):
        status, payload, _ = http(f"{self.base}/api/nope")
        self.assertEqual(status, 404)

    def test_conversation_detail_and_after_seq_differential_sync(self):
        status, payload, _ = http(f"{self.base}/api/conversations/{self.conv_id}")
        self.assertEqual(status, 200)
        self.assertEqual(payload["id"], self.conv_id)
        self.assertTrue(isinstance(payload["events"], list))
        self.assertEqual(len(payload["events"]), 4)
        self.assertEqual(payload["last_seq"], 3)

        status, diff_payload, _ = http(f"{self.base}/api/conversations/{self.conv_id}?after_seq=1")
        self.assertEqual(status, 200)
        self.assertEqual(len(diff_payload["events"]), 2)
        self.assertEqual(diff_payload["events"][0]["kind"], "ObservationEvent")
        self.assertEqual(diff_payload["events"][1]["kind"], "MessageEvent")

        status, empty_diff, _ = http(f"{self.base}/api/conversations/{self.conv_id}?after_seq=3")
        self.assertEqual(status, 200)
        self.assertEqual(empty_diff["events"], [])

    def test_messages_idempotency_key_deduplicates_replays(self):
        idem_key = f"idem-{int(time.time() * 1000)}-abc"
        status1, payload1, _ = http(
            f"{self.base}/api/conversations/{self.conv_id}/messages",
            method="POST",
            body={"text": "message hors-ligne rejoué", "submit": True},
            headers={"X-Idempotency-Key": idem_key},
        )
        self.assertEqual(status1, 200)
        self.assertTrue(payload1["ok"])
        self.assertFalse(payload1.get("deduplicated", False))
        self.assertEqual(payload1.get("idempotency_key"), idem_key)

        status_after1, detail1, _ = http(f"{self.base}/api/conversations/{self.conv_id}?after_seq=3")
        self.assertEqual(status_after1, 200)
        count_after_first = len(detail1["events"])
        self.assertGreaterEqual(count_after_first, 1)

        # Replay with the exact same X-Idempotency-Key -> must deduplicate
        status2, payload2, _ = http(
            f"{self.base}/api/conversations/{self.conv_id}/messages",
            method="POST",
            body={"text": "message hors-ligne rejoué", "submit": True},
            headers={"X-Idempotency-Key": idem_key},
        )
        self.assertEqual(status2, 200)
        self.assertTrue(payload2["ok"])
        self.assertTrue(payload2.get("deduplicated"))
        self.assertEqual(payload2.get("idempotency_key"), idem_key)

        status_after2, detail2, _ = http(f"{self.base}/api/conversations/{self.conv_id}?after_seq=3")
        self.assertEqual(status_after2, 200)
        self.assertEqual(len(detail2["events"]), count_after_first)

        # Clean up the added event file so other tests see the original 4 events if needed
        conv_events = self.tmp / "dev_conversations" / self.conv_id / "events"
        for f in conv_events.glob("event-00004-*.json"):
            f.unlink(missing_ok=True)

    def test_default_data_dir_cross_platform(self):
        import importlib.util
        from unittest import mock

        spec = importlib.util.spec_from_file_location("bridge_mod", str(BRIDGE))
        mod = importlib.util.module_from_spec(spec)
        spec.loader.exec_module(mod)

        with mock.patch.object(mod.sys, "platform", "linux"), mock.patch.object(mod.os, "name", "posix"):
            with mock.patch.dict(mod.os.environ, {"XDG_DATA_HOME": "/tmp/custom-xdg"}, clear=False):
                self.assertEqual(mod._default_data_dir(), Path("/tmp/custom-xdg/.MashFlow"))
            with mock.patch.dict(mod.os.environ, {"XDG_DATA_HOME": ""}, clear=False):
                self.assertEqual(mod._default_data_dir(), Path.home() / ".local" / "share" / ".MashFlow")

        with mock.patch.object(mod.sys, "platform", "darwin"), mock.patch.object(mod.os, "name", "posix"):
            self.assertEqual(
                mod._default_data_dir(),
                Path.home() / "Library" / "Application Support" / ".MashFlow",
            )

        with mock.patch.object(mod.sys, "platform", "win32"):
            with mock.patch.dict(mod.os.environ, {"APPDATA": "C:/Users/Test/AppData/Roaming"}, clear=False):
                self.assertEqual(
                    mod._default_data_dir(),
                    Path("C:/Users/Test/AppData/Roaming") / ".MashFlow",
                )


class AuthTest(unittest.TestCase):
    """The pairing code must gate every /api route."""

    @classmethod
    def setUpClass(cls):
        cls.tmp = Path(tempfile.mkdtemp(prefix="mashflow-bridge-auth-"))
        cls.port = free_port()
        env = dict(os.environ)
        env["MASHFLOW_DATA_DIR"] = str(cls.tmp)
        cls.proc = subprocess.Popen(
            [sys.executable, str(BRIDGE), "--port", str(cls.port), "--host", "127.0.0.1", "--token", "424242"],
            env=env,
            stdout=subprocess.PIPE,
            stderr=subprocess.PIPE,
            text=True,
        )
        cls.base = f"http://127.0.0.1:{cls.port}"
        deadline = time.time() + 25
        while time.time() < deadline:
            try:
                if http(f"{cls.base}/api/health").get("__dummy__") is None:
                    break
            except Exception:
                time.sleep(0.25)

    @classmethod
    def tearDownClass(cls):
        cls.proc.terminate()
        try:
            cls.proc.communicate(timeout=10)
        except subprocess.TimeoutExpired:  # pragma: no cover
            cls.proc.kill()
        shutil.rmtree(cls.tmp, ignore_errors=True)

    def test_api_requires_token(self):
        status, payload, _ = http(f"{self.base}/api/conversations")
        self.assertEqual(status, 401)

    def test_api_accepts_header_token(self):
        status, payload, _ = http(f"{self.base}/api/conversations", headers={"X-MashFlow-Token": "424242"})
        self.assertEqual(status, 200)

    def test_api_accepts_query_token(self):
        status, payload, _ = http(f"{self.base}/api/health?token=424242")
        self.assertEqual(status, 200)
        self.assertEqual(payload["auth"], True)

    def test_static_stays_public(self):
        status, payload, _ = http(f"{self.base}/")
        self.assertEqual(status, 200)

    def test_hmac_signature_and_security_helpers(self):
        # #81: HMAC signature verification
        ts = str(int(time.time()))
        sig = bridge.compute_bridge_hmac("424242", ts, "GET", "/api/conversations")
        self.assertTrue(bridge.verify_hmac_signature("424242", ts, "GET", "/api/conversations", sig))
        self.assertFalse(bridge.verify_hmac_signature("424242", ts, "GET", "/api/conversations", "00" * 32))
        self.assertFalse(bridge.verify_hmac_signature("424242", "1000", "GET", "/api/conversations", sig))

        status, _, _ = http(
            f"{self.base}/api/conversations",
            headers={
                "X-MashFlow-Token": "424242",
                "X-MashFlow-Timestamp": ts,
                "X-MashFlow-Signature": sig,
            },
        )
        self.assertEqual(status, 200)

        # #85: Anti-Path-Traversal workspace confinement
        with self.assertRaises(PermissionError):
            bridge.ensure_within_workspace(self.tmp, "../../etc/passwd")

        # #87: Purge temp audio files
        audio_tmp = Path(self.tmp) / "mashflow_tts_test123.wav"
        audio_tmp.write_bytes(b"RIFF")
        removed = bridge.purge_temp_audio_files(max_age_seconds=0.0, temp_dir=Path(self.tmp))
        self.assertEqual(removed, 1)
        self.assertFalse(audio_tmp.exists())


class SelfTest(unittest.TestCase):
    def test_bridge_selftest_exits_zero(self):
        env = dict(os.environ)
        tmp = tempfile.mkdtemp(prefix="mashflow-selftest-")
        env["MASHFLOW_DATA_DIR"] = tmp
        try:
            proc = subprocess.run(
                [sys.executable, str(BRIDGE), "--selftest"],
                env=env,
                capture_output=True,
                text=True,
                timeout=120,
            )
            self.assertEqual(proc.returncode, 0, proc.stdout + proc.stderr)
            self.assertIn("RESULT", proc.stdout)
        finally:
            shutil.rmtree(tmp, ignore_errors=True)


if __name__ == "__main__":
    unittest.main()
