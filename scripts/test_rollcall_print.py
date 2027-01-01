#!/usr/bin/env python3
"""Tests of the slicer script (frontend/static/rollcall-print.py), run the way
a slicer runs it, against a pretend Rollcall on this computer.

Run it from anywhere: python3 scripts/test_rollcall_print.py. CI runs it
(tests.yml).
"""

import http.server
import json
import os
import shutil
import subprocess
import sys
import tempfile
import threading
import unittest
import urllib.parse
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
        self.send_response(self.server.answer)
        self.send_header("Content-Length", "0")
        self.end_headers()

    def log_message(self, *_):
        pass


class SlicerScript(unittest.TestCase):
    def setUp(self):
        self.rollcall = http.server.HTTPServer(("127.0.0.1", 0), Rollcall)
        self.rollcall.seen = []
        self.rollcall.answer = 201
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


if __name__ == "__main__":
    unittest.main()
