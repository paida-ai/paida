"""Guardrails for Studio 12.3's offline desktop replay."""
from __future__ import annotations

import base64
import json
from pathlib import Path
import runpy
import tempfile
import unittest
from unittest.mock import patch

import director_generation_fixture as fixture

DRIVER = runpy.run_path(str(Path(__file__).with_name("check-director-generation.py")))
recipe = DRIVER["recipe"]
REVIEW = DRIVER["REVIEW"]
GENERATE = DRIVER["GENERATE"]
PARAMETERS = DRIVER["PARAMETERS"]


class DirectorGenerationTests(unittest.TestCase):
    def test_one_chat_send_and_one_media_click_only_for_explicit_generation(self):
        for phase in DRIVER["PHASES"]:
            with self.subTest(phase=phase):
                args, events = recipe(phase)
                times = [e["t"] for e in events]
                self.assertEqual(times, sorted(set(times)))
                clicks = [e["key"] for e in events if e.get("type") is None]
                self.assertNotIn("director-scope-images", clicks)
                self.assertNotIn("director-confirm-send", clicks)
                self.assertNotIn(REVIEW + "-confirm", clicks)
                self.assertEqual(clicks.count("director-send"), int(phase not in DRIVER["PRESEND"]))
                if phase in DRIVER["SUBMITS"]:
                    direct = phase in DRIVER["DIRECT"]
                    submit = GENERATE if direct else REVIEW + "-submit"
                    self.assertLess(clicks.index("director-send"), clicks.index(submit))
                    self.assertEqual(clicks.count(GENERATE) + clicks.count(REVIEW + "-submit"), 1)
                    self.assertEqual(PARAMETERS in clicks, not direct)
                    self.assertNotIn(REVIEW + "-recheck", clicks)
                if phase == "image-done":
                    self.assertEqual(args["resolution"], "2K")
                    self.assertLess(clicks.index(REVIEW + "-resolution-1"), clicks.index(REVIEW + "-submit"))
                if args["kind"] == "video":
                    a, b = [clicks.index("stage3d-generation-source-" + str(i)) for i in (4, 2)]
                    self.assertLess(a, b)
                    self.assertEqual(args["reference_ids"], [4, 2])

    def test_synthetic_credential_free_configuration(self):
        for mode in ("unknown", "review"):
            with self.subTest(mode=mode), tempfile.TemporaryDirectory() as tmp:
                host = Path(tmp) / "host"
                server = fixture.LocalDirector()
                server.base_url = "http://127.0.0.1:33003/v1"
                DRIVER["config"](host, server, mode)
                config_path = fixture.fix.default_config_dir(host) / "generation.json"
                settings = json.loads(config_path.read_text(encoding="utf8"))
                fixture.fix.assert_local_config(settings)
                script = settings["services"][1]["plugin"]["source"]
                self.assertEqual("estimate: function (input) {\n      return null;" in script,
                                 mode == "unknown")

    def test_chat_refuses_attachments_private_ids_or_unrequested_nodes(self):
        server = fixture.LocalDirector()
        block = chr(96) * 3
        content = "DATA\n" + block + 'json\n{"references":[{"node_id":2}]}\n' + block
        data = {
            "tools": [{"function": {"name": "propose_generation"}}],
            "messages": [{"role": "user", "content": content}],
        }
        for extra, valid in (("", True), (" data:image/png;base64,abcd", False),
                             (" task_id", False), (" main_take_id", False), (" file:///tmp/a", False)):
            with self.subTest(extra=extra):
                request = json.loads(json.dumps(data))
                request["messages"][0]["content"] += extra
                code, _, _ = server.dispatch("POST", fixture.CHAT, {}, json.dumps(request).encode())
                self.assertEqual(code == 200, valid)
        server.args = fixture.proposal(True)
        with self.assertRaisesRegex(ValueError, "references"):
            server.chat(data)

    def test_unknown_quote_script_is_byte_stable_with_windows_text_output(self):
        # Emulate Windows text mode even when the checks run on a Unix host.
        write = Path.write_text

        def windows_text(path, data, *args, **kwargs):
            if path.suffix == ".js":
                data = data.replace("\n", "\r\n")
            return write(path, data, *args, **kwargs)

        with tempfile.TemporaryDirectory() as tmp:
            base = Path(tmp)
            host = base / "host"
            server = fixture.LocalDirector()
            server.base_url = "http://127.0.0.1:33003/v1"
            plugin = base / "windows-source.js"
            plugin.write_bytes(fixture.fix.PLUGIN_PATH.read_text(encoding="utf8").replace("\n", "\r\n").encode())
            with patch.object(fixture.fix, "PLUGIN_PATH", plugin), patch.object(Path, "write_text", windows_text):
                DRIVER["config"](host, server, "unknown")
            raw = (base / "no-price.js").read_bytes()
            self.assertTrue(b"\r" not in raw, "Host newline translation modified the pinned fixture")
            config_path = fixture.fix.default_config_dir(host) / "generation.json"
            settings = json.loads(config_path.read_text(encoding="utf8"))
            self.assertEqual(settings["services"][1]["plugin"]["source"].encode(), raw)
            fixture.fix.assert_local_config(settings)

    def test_reversed_first_last_frames_fail_even_with_two_png_parts(self):
        server = fixture.LocalDirector()
        server.args = fixture.proposal(True)
        server.digests = {4: "poster", 2: "photo"}

        def url(payload):
            return "data:image/png;base64," + base64.b64encode(payload).decode("ascii")

        body = {
            "model": "generic-video-v1", "prompt": fixture.VIDEO_PROMPT,
            "aspect_ratio": "16:9", "resolution": "720p", "seconds": 5, "generate_audio": False,
            "first_frame": url(b"poster"), "last_frame": url(b"photo"),
        }
        with patch.object(fixture, "pixels", lambda content: content.decode("ascii")):
            self.assertEqual(server.media(fixture.VIDEO, body)[0], 200)
            with self.assertRaisesRegex(ValueError, "fields"):
                server.media(fixture.VIDEO, {**body, "extra": url(b"other")})
            body["first_frame"], body["last_frame"] = body["last_frame"], body["first_frame"]
            with self.assertRaisesRegex(ValueError, "order"):
                server.media(fixture.VIDEO, body)

    def test_reject_out_of_bounds_and_stale_totals(self):
        rows = [{"key": REVIEW + "-" + key, "rect": [0, 0, 30, 30], "label": ""}
                for key in ("settings", "prompt", "service", "model", "recheck", "cancel", "submit", "cost")]
        rows[-1]["label"] = "预估 0.03 USD"
        rows[-2]["label"] = "生成"
        with self.assertRaisesRegex(ValueError, "Stale"):
            DRIVER["inspect"]("changed", rows)
        rows[-1]["label"] = "生成时将检查参数和费用"
        DRIVER["inspect"]("changed", rows)
        rows[-1]["rect"][0] = -100
        with self.assertRaisesRegex(ValueError, "bounds"):
            DRIVER["inspect"]("changed", rows)


if __name__ == "__main__":
    unittest.main()
