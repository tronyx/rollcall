#!/usr/bin/env python3
"""Tests of the slicer script (frontend/static/rollcall-print.py), run the way
a slicer runs it, against a pretend Rollcall and a pretend Rollcall Connector on
this computer. The real Rollcall Connector's tests run the script too: in Docker's
(backend/connector/src/web/slices/tests.rs) and the Windows app's
(backend/connector-tray/src/windows/pipe.rs).

Run it from anywhere: python3 scripts/test_rollcall_print.py. CI runs it
(tests.yml).
"""

import datetime
import hashlib
import http.server
import json
import os
import shutil
import ssl
import subprocess
import sys
import tempfile
import threading
import unittest
import urllib.parse
import uuid
from pathlib import Path

SCRIPT = Path(__file__).resolve().parent.parent / "frontend/static/rollcall-print.py"

GCODE = """\
; HEADER_BLOCK_START
; BambuStudio 02.04.00.70
; model printing time: 2h 41m 22s; total estimated time: 2h 48m 0s
; filament: 1
; total filament weight [g] : 7.5
; HEADER_BLOCK_END
; CONFIG_BLOCK_START
; filament_settings_id = "Bambu PLA Basic @BBL X1C"
; filament_type = PLA
; filament_colour = #00AE42
; post_process = "python rollcall-print.py --token rc_secret"
; printer_settings_id = Bambu Lab X1 Carbon 0.4 nozzle
; printer_notes = mine
; CONFIG_BLOCK_END
G1 X1 Y1
;TYPE:Outer wall
; filament used [g] = 7.5
"""


class Rollcall(http.server.BaseHTTPRequestHandler):
    def do_POST(self):
        size = int(self.headers["Content-Length"])
        self.server.seen.append((self.path, self.headers, self.rfile.read(size).decode()))
        self.do_answer()

    def do_answer(self):
        says = self.server.says
        said = says.encode() if isinstance(says, str) else json.dumps(says).encode()
        self.send_response(self.server.answer)
        self.send_header("Content-Type", "text/html" if isinstance(says, str) else "application/json")
        if self.server.answer in (302, 307):
            self.send_header("Location", "/login")
        self.send_header("Content-Length", str(len(said)))
        self.end_headers()
        self.wfile.write(said)

    def do_GET(self):
        # Where a sign-in page in front of Rollcall sends everyone.
        self.server.answer, self.server.says = 200, "<!doctype html>Sign in"
        self.server.seen.append((self.path, self.headers, ""))
        self.do_answer()

    def log_message(self, *_):
        pass


class Base(unittest.TestCase):
    def setUp(self):
        self.rollcall = http.server.HTTPServer(("127.0.0.1", 0), Rollcall)
        self.rollcall.seen = []
        self.rollcall.answer = 201
        self.rollcall.says = None
        threading.Thread(target=self.rollcall.serve_forever, daemon=True).start()
        self.addCleanup(self.rollcall.server_close)
        self.addCleanup(self.rollcall.shutdown)
        self.url = f"http://127.0.0.1:{self.rollcall.server_port}"
        # A space in the path, as in many people's.
        self.dir = Path(tempfile.mkdtemp(prefix="rollcall print "))
        self.addCleanup(shutil.rmtree, self.dir, ignore_errors=True)
        shutil.copy(SCRIPT, self.dir)
        self.gcode = self.dir / "Dragon plate.gcode"
        self.gcode.write_text(GCODE, encoding="utf-8")

    def settings(self, text, encoding="utf-8"):
        path = self.dir / "rollcall-print.json"
        path.write_text(text if isinstance(text, str) else json.dumps(text), encoding=encoding)
        path.chmod(0o600)
        return path

    def run_it(self, *args, **env):
        """Runs the script's line, which must never fail the slice."""
        base = {k: v for k, v in os.environ.items() if k not in ("ROLLCALL_TOKEN", "SLIC3R_PP_OUTPUT_NAME")}
        done = subprocess.run(
            [sys.executable, str(self.dir / SCRIPT.name), *args, str(self.gcode)],
            capture_output=True,
            text=True,
            timeout=30,
            env={**base, **env},
        )
        self.assertEqual(done.returncode, 0, done.stderr)
        self.assertNotIn("Traceback", done.stderr)
        self.assertEqual(self.gcode.read_text(encoding="utf-8"), GCODE)
        return done.stdout + done.stderr

    def sent(self):
        self.assertEqual(len(self.rollcall.seen), 1)
        path, headers, body = self.rollcall.seen[0]
        url = urllib.parse.urlsplit(path)
        return url.path, dict(urllib.parse.parse_qsl(url.query)), headers, body


class StraightToRollcall(Base):
    def test_settings_file(self):
        self.settings({"url": self.url + "/", "token": "rc_file"})
        self.assertIn("waiting to be printed", self.run_it())
        path, query, headers, _ = self.sent()
        self.assertEqual(path, "/api/prints")
        self.assertEqual(query, {"name": "Dragon plate.gcode"})
        self.assertEqual(headers["Authorization"], "Bearer rc_file")

    def test_settings_file_saved_by_notepad(self):
        self.settings({"url": self.url, "token": "rc_file"}, encoding="utf-8-sig")
        self.run_it()
        self.assertEqual(self.sent()[2]["Authorization"], "Bearer rc_file")

    def test_options_still_work_without_a_file(self):
        self.run_it("--url", self.url, "--token", "rc_line", "--printed", "--name", "Fox")
        _, query, headers, _ = self.sent()
        self.assertEqual(query, {"name": "Fox", "printed": "true"})
        self.assertEqual(headers["Authorization"], "Bearer rc_line")

    def test_option_then_environment_then_file(self):
        self.settings({"url": "http://127.0.0.1:1", "token": "rc_file"})
        self.run_it("--url", self.url, ROLLCALL_TOKEN="rc_env")
        self.run_it("--url", self.url, "--token", "rc_line", ROLLCALL_TOKEN="rc_env")
        tokens = [headers["Authorization"] for _, headers, _ in self.rollcall.seen]
        self.assertEqual(tokens, ["Bearer rc_env", "Bearer rc_line"])

    def test_real_name_from_the_slicer(self):
        self.run_it("--url", self.url, SLIC3R_PP_OUTPUT_NAME="/prints/Fox.gcode")
        self.assertEqual(self.sent()[1]["name"], "Fox.gcode")

    def test_sends_only_what_rollcall_reads(self):
        self.run_it("--url", self.url)
        body = self.sent()[3]
        for left_out in ("post_process", "rc_secret", "printer_notes", "G1", "TYPE"):
            self.assertNotIn(left_out, body)
        for kept in (
            "; BambuStudio 02.04.00.70",
            "; model printing time: 2h 41m 22s; total estimated time: 2h 48m 0s",
            "; filament: 1",
            "; total filament weight [g] : 7.5",
            '; filament_settings_id = "Bambu PLA Basic @BBL X1C"',
            "; filament_type = PLA",
            "; filament_colour = #00AE42",
            "; printer_settings_id = Bambu Lab X1 Carbon 0.4 nozzle",
            "; filament used [g] = 7.5",
        ):
            self.assertIn(kept + "\n", body)

    def test_a_settings_file_that_cant_be_used(self):
        for text in ('{"url": ', "[]", '{"url": 5}', '{"url": "x", "token": ["rc_"]}'):
            with self.subTest(text):
                self.settings(text)
                self.assertIn("rollcall-print.json", self.run_it())
        self.assertEqual(self.rollcall.seen, [])

    def test_the_token_was_never_put_in(self):
        self.settings({"url": self.url, "token": "PASTE-YOUR-TOKEN-HERE"})
        self.assertIn("token", self.run_it())
        self.assertEqual(self.rollcall.seen, [])

    def test_no_address(self):
        self.assertIn("rollcall-print.json", self.run_it())

    def test_a_wrong_option_doesnt_fail_the_slice(self):
        self.assertIn("--tokn", self.run_it("--url", self.url, "--tokn", "rc_x"))
        self.assertEqual(self.rollcall.seen, [])

    def test_a_token_in_the_line_is_pointed_out(self):
        self.assertIn("project files", self.run_it("--url", self.url, "--token", "rc_line"))

    def test_says_what_it_is(self):
        # Cloudflare refuses what Python calls itself (error 1010).
        self.run_it("--url", self.url)
        self.assertTrue(self.sent()[2]["User-Agent"].startswith("rollcall-print"))

    def test_a_sign_in_page_isnt_rollcall(self):
        for answer in (200, 302, 307):
            with self.subTest(answer):
                self.rollcall.answer, self.rollcall.says = answer, "<!doctype html>Sign in"
                said = self.run_it("--url", self.url, "--token", "rc_line")
                self.assertNotIn("waiting to be printed", said)
                self.assertIn("isn't Rollcall", said)
                # The token goes nowhere else.
                self.assertEqual([path for path, _, _ in self.rollcall.seen if "login" in path], [])

    def test_a_proxy_that_hides_a_refused_token(self):
        # nginx can turn Rollcall's own 401 into its sign-in page.
        for answer in (302, 307, 401):
            with self.subTest(answer):
                self.rollcall.answer, self.rollcall.says = answer, "<!doctype html>Sign in"
                self.assertIn("API token", self.run_it("--url", self.url, ROLLCALL_TOKEN="rc_old"))

    def test_refused_by_something_in_front(self):
        self.rollcall.answer, self.rollcall.says = 403, "error code: 1010"
        said = self.run_it("--url", self.url)
        self.assertIn("isn't Rollcall", said)
        self.assertIn("1010", said)
        self.assertNotIn("API token", said)

    def test_refused_and_unreachable(self):
        self.rollcall.answer = 401
        self.assertIn("API token", self.run_it("--url", self.url, "--token", "rc_old"))
        self.assertIn("couldn't reach", self.run_it("--url", "http://127.0.0.1:1"))

    @unittest.skipIf(os.name == "nt", "Windows has no such file modes")
    def test_a_file_others_can_read_is_pointed_out(self):
        path = self.settings({"url": self.url, "token": "rc_file"})
        self.assertNotIn("chmod", self.run_it())
        path.chmod(0o644)
        self.assertIn("chmod 600", self.run_it())

    @unittest.skipIf(os.name == "nt", "the app for Windows is tested with the app")
    def test_the_app_for_windows_is_only_there(self):
        self.assertIn("Windows", self.run_it("--connector"))


@unittest.skipUnless(shutil.which("openssl"), "needs openssl to make a certificate")
class ThroughTheConnector(Base):
    """The same script with a settings file from the Rollcall Connector's page."""

    @classmethod
    def setUpClass(cls):
        cls.certs = Path(tempfile.mkdtemp())
        cls.addClassCleanup(shutil.rmtree, cls.certs, ignore_errors=True)
        cls.cert, cls.key = str(cls.certs / "cert.pem"), str(cls.certs / "key.pem")
        subprocess.run(
            ["openssl", "req", "-x509", "-newkey", "ec", "-pkeyopt", "ec_paramgen_curve:prime256v1", "-nodes"]
            + ["-subj", "//CN=test" if os.name == "nt" else "/CN=test", "-days", "2"]
            + ["-keyout", cls.key, "-out", cls.cert],
            check=True,
            capture_output=True,
        )
        der = ssl.PEM_cert_to_DER_cert(Path(cls.cert).read_text())
        cls.fingerprint = ":".join(f"{b:02X}" for b in hashlib.sha256(der).digest())

    def setUp(self):
        super().setUp()
        self.connector = http.server.ThreadingHTTPServer(("127.0.0.1", 0), Rollcall)
        self.connector.seen, self.connector.answer, self.connector.says = [], 202, None
        tls = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
        tls.minimum_version = ssl.TLSVersion.TLSv1_3
        tls.load_cert_chain(self.cert, self.key)
        self.connector.socket = tls.wrap_socket(self.connector.socket, server_side=True)
        threading.Thread(target=self.connector.serve_forever, daemon=True).start()
        self.addCleanup(self.connector.server_close)
        self.addCleanup(self.connector.shutdown)
        self.address = f"https://127.0.0.1:{self.connector.server_port}"

    def connector_file(self, **over):
        file = {"connector": self.address, "fingerprint": self.fingerprint, "code": "rcs_x"}
        self.settings({**file, **over})

    def test_hands_over_the_slice(self):
        self.connector_file()
        before = datetime.datetime.now(datetime.timezone.utc)
        self.assertIn("passes it on", self.run_it(SLIC3R_PP_OUTPUT_NAME="/prints/Füchse.gcode"))
        self.run_it()
        (path, headers, body), (_, _, again) = self.connector.seen
        self.assertEqual(path, "/api/slice")
        self.assertEqual(headers["Authorization"], "Bearer rcs_x")
        body, again = json.loads(body), json.loads(again)
        self.assertEqual(set(body), {"id", "name", "sliced_at", "gcode"})
        self.assertEqual(body["name"], "Füchse.gcode")
        self.assertIn("; filament used [g] = 7.5\n", body["gcode"])
        self.assertNotIn("rc_secret", body["gcode"])
        self.assertNotEqual(uuid.UUID(body["id"]), uuid.UUID(again["id"]))
        sliced = datetime.datetime.fromisoformat(body["sliced_at"].replace("Z", "+00:00"))
        self.assertLess(abs(sliced - before), datetime.timedelta(seconds=30))
        self.assertEqual(self.rollcall.seen, [])

    def test_another_certificate_gets_nothing(self):
        self.connector_file(fingerprint="AB:" * 31 + "AB")
        self.assertIn("certificate", self.run_it())
        self.assertEqual(self.connector.seen, [])

    def test_never_without_https(self):
        self.connector_file(connector=self.url)
        self.assertIn("rollcall-print.json", self.run_it())
        self.assertEqual(self.rollcall.seen, [])

    def test_printed_waits_all_the_same(self):
        self.connector_file()
        said = self.run_it("--printed")
        self.assertIn("--printed", said)
        self.assertEqual(len(self.connector.seen), 1)

    def test_says_what_the_connector_says(self):
        self.connector_file()
        self.connector.answer = 401
        self.connector.says = {"error": {"code": "wrong_code", "message": "Add this computer."}}
        self.assertIn("Add this computer.", self.run_it())
        self.connector_file(connector="https://127.0.0.1:1")
        self.assertIn("couldn't reach", self.run_it())

    def test_an_address_in_the_line_goes_straight_to_rollcall(self):
        self.connector_file()
        self.run_it("--url", self.url, "--token", "rc_line")
        self.assertEqual(self.sent()[2]["Authorization"], "Bearer rc_line")
        self.assertEqual(self.connector.seen, [])

    def test_a_file_with_something_missing(self):
        for gone in ("fingerprint", "code"):
            self.connector_file(**{gone: ""})
            self.assertIn("rollcall-print.json", self.run_it())
        self.assertEqual(self.connector.seen, [])


if __name__ == "__main__":
    unittest.main()
