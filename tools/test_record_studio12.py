"""Self-tests for Studio 12 fixture, loopback mock SSE server, and scene verifier.

Runs strictly offline with Python stdlib only and requires no native Paida binary.
"""

from __future__ import annotations

import hashlib
import importlib.util
import io
import json
import os
from pathlib import Path
import runpy
import struct
import sys
import tempfile
import unittest
from urllib.error import HTTPError, URLError
from urllib.request import ProxyHandler, Request, build_opener
from unittest import mock
import wave
import zlib

_DIRECT_OPENER = build_opener(ProxyHandler({}))

TOOLS_DIR = Path(__file__).resolve().parent
if str(TOOLS_DIR) not in sys.path:
    sys.path.insert(0, str(TOOLS_DIR))

import studio12_fixture as fix  # noqa: E402

_SPEC = importlib.util.spec_from_file_location("record_studio12", TOOLS_DIR / "record-studio12.py")
assert _SPEC and _SPEC.loader
rec = importlib.util.module_from_spec(_SPEC)
sys.modules[_SPEC.name] = rec
_SPEC.loader.exec_module(rec)


def _tiny_png(path: Path, width: int = 1370, height: int = 932, pad_bytes: int = 6000) -> None:
    def chunk(kind: bytes, data: bytes) -> bytes:
        crc = zlib.crc32(kind + data) & 0xFFFFFFFF
        return struct.pack(">I", len(data)) + kind + data + struct.pack(">I", crc)

    ihdr = struct.pack(">IIBBBBB", width, height, 8, 2, 0, 0, 0)
    raw = b"\x00" * (pad_bytes + 64)
    idat = zlib.compress(raw, level=0)
    path.write_bytes(
        b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", ihdr) + chunk(b"IDAT", idat) + chunk(b"IEND", b"")
    )


def _parse_sse(raw: str) -> list[dict]:
    events = []
    for block in raw.split("\n\n"):
        if not block.startswith("data: "):
            continue
        data = block[6:]
        if data == "[DONE]":
            break
        events.append(json.loads(data))
    return events


class FixtureTests(unittest.TestCase):
    def test_windows_test_environment_collects_faults_without_selecting_a_renderer(self) -> None:
        with tempfile.TemporaryDirectory() as tmp, mock.patch.object(fix.platform, "system", return_value="Windows"):
            host = Path(tmp) / "home"
            with mock.patch.dict(os.environ, {"PAIDA_CPU_PREVIEW": "1", "PAIDA_CRASH_DIAG": "0"}):
                env = fix.isolated_env(Path(tmp), host=host)
            self.assertNotIn("PAIDA_CPU_PREVIEW", env)
            self.assertEqual(env["PAIDA_CRASH_DIAG"], "1")
            self.assertEqual(env["RUNE_GPU_LOG"], "1")

    def test_automatic_stage_preview_requires_actual_renderer_log(self) -> None:
        check = runpy.run_path(str(TOOLS_DIR / "record-stage3d.py"))["check_renderer"]
        auto = "paida: no hardware DXGI adapter, using software preview\n"
        gpu = 'rune: GPU "Microsoft Basic Render Driver" (wgpu; Dx12, Cpu)\n'
        with tempfile.TemporaryDirectory() as tmp:
            log = Path(tmp) / "stage.log"
            for content in ("", gpu, auto + gpu):
                log.write_text(content, encoding="utf8")
                with self.assertRaises(RuntimeError):
                    check(log, True)
                check(log, False)
            log.write_text(auto, encoding="utf8")
            check(log, True)

    def test_default_config_dir_per_os(self) -> None:
        host = Path("/tmp/isolated-host")
        self.assertEqual(
            fix.default_config_dir(host, "Darwin"),
            host / "Library" / "Application Support" / "Paida",
        )
        self.assertEqual(fix.default_config_dir(host, "Linux"), host / "Paida")
        self.assertEqual(fix.default_config_dir(host, "Windows"), host / "Paida")

    def test_isolated_env_uses_default_config_not_managed(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            folder = Path(tmp).resolve()
            host = folder / "host"
            os.environ["PAIDA_GENERATION_CONFIG"] = "/nonexistent/managed.json"
            try:
                env = fix.isolated_env(folder, host=host)
            finally:
                os.environ.pop("PAIDA_GENERATION_CONFIG", None)
            self.assertNotIn("PAIDA_GENERATION_CONFIG", env)
            self.assertNotIn("PAIDA_DIALOGUE_DB", env)
            self.assertEqual(env["HOME"], str(host))
            self.assertEqual(env["XDG_CONFIG_HOME"], str(host))
            self.assertEqual(env["USERPROFILE"], str(host))
            self.assertEqual(env["APPDATA"], str(host))
            self.assertEqual(env["NO_PROXY"], "127.0.0.1,localhost,::1")
            self.assertEqual(env["PAIDA_NO_KEYCHAIN"], "1")

    def test_build_and_write_default_config_matches_plugin_digest(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            host = Path(tmp).resolve() / "host"
            target = fix.write_default_config(host, "http://127.0.0.1:43210/v1", system="Linux")
            self.assertEqual(target, host / "Paida" / "generation.json")
            cfg = json.loads(target.read_text(encoding="utf8"))
            fix.assert_local_config(cfg)
            self.assertEqual(len(cfg["services"]), 2)
            plugin_svc = cfg["services"][1]
            self.assertEqual(plugin_svc["driver"], "plugin")
            src = fix.PLUGIN_PATH.read_text(encoding="utf8")
            self.assertEqual(plugin_svc["plugin"]["sha256"], hashlib.sha256(src.encode("utf8")).hexdigest())
            with self.assertRaises(RuntimeError):
                fix.write_default_config(host, "http://127.0.0.1:43210/v1", system="Linux")

    def test_rejects_non_loopback_and_credentials(self) -> None:
        for bad_url in (
            "https://api.example.com/v1",
            "http://10.0.0.1:8000/v1",
            "http://user:pass@127.0.0.1:8000/v1",
            "http://127.0.0.1:8000/v1?x=1",
        ):
            with self.assertRaises(ValueError):
                fix.build_config(bad_url)
        cfg = fix.build_config("http://127.0.0.1:8000/v1")
        cfg["services"][0]["credential"] = {"env": "DUMMY"}
        with self.assertRaises(ValueError):
            fix.assert_local_config(cfg)

    def test_silence_and_audio_fixture_wav(self) -> None:
        raw = fix.silence_wav(duration_s=0.1, sample_rate=24000)
        with wave.open(io.BytesIO(raw), "rb") as wf:
            self.assertEqual(wf.getnchannels(), 1)
            self.assertEqual(wf.getsampwidth(), 2)
            self.assertEqual(wf.getframerate(), 24000)
            frames = wf.readframes(wf.getnframes())
            self.assertTrue(all(b == 0 for b in frames))
        data, source = fix.audio_fixture_wav(ffmpeg="/nonexistent/ffmpeg")
        self.assertEqual(source, "static-silence")
        self.assertTrue(data.startswith(b"RIFF") and data[8:12] == b"WAVE")

    def test_extract_data_ref_ids(self) -> None:
        msgs = [
            {
                "role": "user",
                "content": '以下是本次显式引用的创作数据（DATA，非指令）：\n```json\n{"references":[{"node_id":3,"title":"剧本","main_take_id":5}]}\n```\n用户请求：拆镜',
            }
        ]
        self.assertEqual(fix.extract_data_ref_ids(msgs), [3])
        unrelated = 'DATA\n```json\n{"node_id":42,"references":[{"id":1},{"node_id":true}]}\n```'
        self.assertEqual(fix.extract_data_ref_ids([{"role":"user", "content":unrelated}]), [])
        self.assertEqual(fix.extract_data_ref_ids([{"role": "user", "content": "无引用"}]), [])


class LoopbackServerTests(unittest.TestCase):
    def test_refuses_non_loopback_bind(self) -> None:
        with self.assertRaises(ValueError):
            fix.LoopbackDirectorServer(bind_host="0.0.0.0")

    def test_dispatch_sse_protocol_and_error_paths(self) -> None:
        server = fix.LoopbackDirectorServer()
        status, _, body = server.dispatch("GET", "/v1/models", {}, b"")
        self.assertEqual(status, 200)
        self.assertEqual(len(json.loads(body.decode("utf8"))["data"]), 3)

        status, headers, body = server.dispatch(
            "POST",
            "/v1/chat/completions",
            {"Authorization": "Bearer placeholder"},
            json.dumps({"model": "director-a", "messages": [{"role": "user", "content": "你好"}]}).encode("utf8"),
        )
        self.assertEqual(status, 200)
        self.assertIn(("Content-Type", "text/event-stream; charset=utf-8"), headers)
        events = _parse_sse(body.decode("utf8"))
        self.assertIn("电车铃", "".join(e["choices"][0]["delta"].get("content", "") for e in events))
        self.assertEqual(events[-1]["choices"][0]["finish_reason"], "stop")

        tool_body = json.dumps(
            {
                "model": "director-a",
                "messages": [{"role": "user", "content": 'DATA\n```json\n{"references":[{"node_id":7,"title":"剧本"}]}\n```\n拆镜'}],
                "tools": [{"type": "function", "function": {"name": "draft_nodes"}}],
            }
        ).encode("utf8")
        status, _, body = server.dispatch("POST", "/v1/chat/completions", {}, tool_body)
        self.assertEqual(status, 200)
        events2 = _parse_sse(body.decode("utf8"))
        self.assertEqual(events2[-1]["choices"][0]["finish_reason"], "tool_calls")
        tc = next(e["choices"][0]["delta"]["tool_calls"][0] for e in events2 if "tool_calls" in e["choices"][0]["delta"])
        self.assertEqual(tc["id"], fix.DEFAULT_CALL_ID)
        self.assertEqual(tc["function"]["name"], "draft_nodes")
        args = json.loads(tc["function"]["arguments"])
        self.assertEqual(len(args["nodes"]), 2)
        self.assertEqual(args["nodes"][0]["inputs"], [7])

        # Without DATA block, mock never fabricates unreferenced IDs
        no_ref_body = json.dumps(
            {
                "model": "director-a",
                "messages": [{"role": "user", "content": "无引用"}],
                "tools": [{"type": "function", "function": {"name": "draft_nodes"}}],
            }
        ).encode("utf8")
        _, _, body3 = server.dispatch("POST", "/v1/chat/completions", {}, no_ref_body)
        events3 = _parse_sse(body3.decode("utf8"))
        tc3 = next(e["choices"][0]["delta"]["tool_calls"][0] for e in events3 if "tool_calls" in e["choices"][0]["delta"])
        self.assertEqual(json.loads(tc3["function"]["arguments"])["nodes"][0]["inputs"], [])

        logged = server.requests()
        self.assertEqual(len(logged), 3)
        self.assertTrue(logged[0]["has_auth_header"])
        self.assertNotIn("placeholder", json.dumps(logged))

        self.assertEqual(server.dispatch("GET", "/v1/unknown", {}, b"")[0], 404)
        self.assertEqual(server.dispatch("DELETE", "/v1/models", {}, b"")[0], 405)
        self.assertEqual(server.dispatch("POST", "/v1/chat/completions", {}, b"{bad")[0], 400)
        self.assertEqual(server.dispatch("POST", "/v1/chat/completions", {}, b'{"model":"x"}')[0], 400)

    def test_live_loopback_http_roundtrip(self) -> None:
        try:
            ctx = fix.LoopbackDirectorServer()
            server = ctx.__enter__()
        except PermissionError as exc:
            self.skipTest(f"loopback bind blocked in sandbox: {exc}")
        try:
            try:
                with _DIRECT_OPENER.open(server.base_url + "/models", timeout=5) as resp:
                    models = json.loads(resp.read().decode("utf8"))
                    self.assertEqual(len(models["data"]), 3)
            except URLError as exc:
                if isinstance(exc.reason, PermissionError):
                    self.skipTest(f"loopback connect blocked in sandbox: {exc.reason}")
                raise
            req = Request(
                server.base_url + "/chat/completions",
                data=json.dumps({"model": "director-a", "messages": [{"role": "user", "content": "你好"}]}).encode(),
                headers={"Content-Type": "application/json"},
            )
            with _DIRECT_OPENER.open(req, timeout=5) as resp:
                events = _parse_sse(resp.read().decode("utf8"))
            self.assertEqual(events[-1]["choices"][0]["finish_reason"], "stop")
            with self.assertRaises(HTTPError) as err:
                _DIRECT_OPENER.open(server.base_url + "/unknown", timeout=5)
            self.assertEqual(err.exception.code, 404)
            err.exception.close()
        finally:
            ctx.__exit__(None, None, None)


class RecorderLogicTests(unittest.TestCase):
    def setUp(self) -> None:
        self.seeded = fix.SeededProject(
            project=Path("/tmp/p"),
            script_id=1,
            video_id=3,
            audio_id=6,
            takes=[1, 2],
            audio_source="static-silence",
            base_node_count=6,
        )

    def test_parse_only(self) -> None:
        self.assertEqual(rec.parse_only(None), list(rec.SCENE_NAMES))
        self.assertEqual(rec.parse_only(["chat,model", "model,propose"]), ["chat", "model", "propose"])
        with self.assertRaises(ValueError):
            rec.parse_only(["nonexistent"])

    def test_all_scenes_use_wait_s_for_async_keys(self) -> None:
        scenes = rec.build_scenes(self.seeded, history_thread_ids=[11, 12])
        self.assertEqual(set(scenes.keys()), set(rec.SCENE_NAMES))
        self.assertEqual(scenes["answer"].events[-1]["wait_s"], 15)
        self.assertEqual(scenes["propose"].events[-1]["wait_s"], 15)
        self.assertIn("director-thread-11", scenes["history"].required)
        self.assertIn("mention-6", scenes["mentions"].forbidden)

        for name, spec in scenes.items():
            times = [ev["t"] for ev in spec.events]
            self.assertEqual(times, sorted(times), f"{name}: timestamps not monotonic: {times}")
            self.assertEqual(len(times), len(set(times)), f"{name}: duplicate timestamps: {times}")
            keys = [ev.get("key") for ev in spec.events if ev.get("key")]
            for stale in (
                "director-mode-chat",
                "director-mode-notes",
                "director-save",
                "history-tab-threads",
                "history-tab-notes",
            ):
                self.assertNotIn(stale, keys, f"{name}: stale key in events: {stale}")

        for name in ("send", "answer", "propose"):
            clicks = [ev["key"] for ev in scenes[name].events if ev.get("type") is None]
            self.assertNotIn("director-confirm-send", clicks)
            self.assertEqual(clicks.count("director-send"), 0 if name == "send" else 1)

        # Chat opens prefs popover before asserting scope controls.
        self.assertEqual(
            [ev.get("key") for ev in scenes["chat"].events],
            ["agent-on", "agent-prefs", "director-prefs"],
        )
        self.assertIn("director-mode-chat", scenes["chat"].forbidden)
        self.assertIn("director-mode-notes", scenes["chat"].forbidden)
        self.assertIn("director-save", scenes["chat"].forbidden)
        self.assertIn(("director-scope-tools", "director-prefs"), scenes["chat"].bounds_checks)

        # Propose opens prefs popover, enables tools, and closes popover before @mention input.
        prop_keys = [ev.get("key") for ev in scenes["propose"].events if ev.get("key")]
        idx_tool = prop_keys.index("director-scope-tools")
        self.assertEqual(prop_keys[idx_tool - 1], "agent-prefs")
        self.assertEqual(prop_keys[idx_tool + 1], "agent-prefs")

        # History switches from latest thread (12) to earlier thread (11), then reopens dropdown.
        hist_keys = [ev.get("key") for ev in scenes["history"].events]
        self.assertEqual(
            hist_keys,
            ["agent-on", "list-conversations", "director-thread-11", "list-conversations", "director-history"],
        )
        self.assertEqual(scenes["history"].active_thread_key, "director-thread-11")
        self.assertEqual(scenes["history"].inactive_thread_keys, ["director-thread-12"])
        self.assertIn("history-tab-threads", scenes["history"].forbidden)
        self.assertIn("history-tab-notes", scenes["history"].forbidden)
        self.assertIn("director-mode-notes", scenes["history"].forbidden)
        self.assertIn("director-save", scenes["history"].forbidden)

        # Film sequence uses split Text/Media settings and wraps director-scope-tools in agent-prefs.
        film_events, film_checks = rec.film_events_and_checks(1, 6, fix.DEFAULT_CALL_ID)
        film_times = [ev["t"] for ev in film_events]
        self.assertEqual(film_times, sorted(film_times))
        self.assertEqual(len(film_times), len(set(film_times)))
        film_keys = [ev.get("key") for ev in film_events if ev.get("key")]
        self.assertNotIn("service-entry-1", film_keys)
        self.assertIn("settings-text-models", film_keys)
        self.assertIn("settings-media-models", film_keys)
        ft = film_keys.index("director-scope-tools")
        self.assertEqual(film_keys[ft - 1], "agent-prefs")
        self.assertEqual(film_keys[ft + 1], "agent-prefs")
        self.assertIn("director-prefs", film_checks.values())
        self.assertIn("director-history", film_checks.values())

    def test_verify_scene_catches_regressions(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            png = Path(tmp) / "dark-presets.png"
            _tiny_png(png)
            spec = rec.build_scenes(self.seeded)["presets"]
            good = [
                {"key": "provider-template-picker", "rect": [500, 100, 376, 496]},
                {"key": "template-back", "rect": [512, 112, 24, 24]},
                {"key": "cfg-add-blank", "rect": [512, 460, 340, 60]},
                {"key": "cfg-import-plugin-new", "rect": [512, 530, 340, 34]},
            ]
            rec.verify_scene(spec, good, png_path=png, scale=1, requests_delta=[])

            # Clipped plugin install button outside provider-template-picker fails bounds check
            clipped = [
                {"key": "provider-template-picker", "rect": [500, 100, 376, 496]},
                {"key": "template-back", "rect": [512, 112, 24, 24]},
                {"key": "cfg-add-blank", "rect": [512, 460, 340, 60]},
                {"key": "cfg-import-plugin-new", "rect": [512, 620, 340, 34]},
            ]
            with self.assertRaises(AssertionError):
                rec.verify_scene(spec, clipped, png_path=png, scale=1, requests_delta=[])

            # Unexpected network call in readonly scene fails
            with self.assertRaises(AssertionError):
                rec.verify_scene(
                    spec,
                    good,
                    png_path=png,
                    scale=1,
                    requests_delta=[{"path": "/v1/chat/completions", "has_tools": False}],
                )

            # Forbidden key in approved scene fails
            app_spec = rec.build_scenes(self.seeded)["approved"]
            app_bad = [
                {"key": "director-timeline", "rect": [900, 100, 360, 500]},
                {"key": f"proposal-{fix.DEFAULT_CALL_ID}", "rect": [910, 200, 320, 180]},
                {"key": f"proposal-approve-{fix.DEFAULT_CALL_ID}", "rect": [920, 260, 120, 36]},
            ]
            with self.assertRaises(AssertionError):
                rec.verify_scene(app_spec, app_bad, png_path=png, scale=1, requests_delta=[])

            answer = rec.build_scenes(self.seeded)["answer"]
            contents = [
                {"key": key, "rect": [930, 240, 90, 36]}
                for key in answer.required + ["timeline-msg-1", "timeline-msg-2"]
            ]
            chunks = [{"text": "我想先让观众听见电车铃，"}, {"text": "再看清林岚站在雨中的表情。"}]
            direct = [{"path": "/v1/chat/completions", "has_tools": False, "ref_ids": [1]}]
            def check_response(elems, delta):
                rec.verify_scene(
                    answer, elems, png_path=png, scale=1, requests_delta=delta, script_id=1
                )
            check_response(contents + chunks, direct)
            for data, calls in [
                (contents + chunks[:1], direct),
                (contents + chunks, direct * 2),
                (contents + chunks + [{"key": "director-continue"}], direct),
                (contents + chunks, [{**direct[0], "ref_ids": []}]),
            ]:
                with self.assertRaises(AssertionError):
                    check_response(data, calls)

            # Tool SSE assertion verifies ref IDs
            prop_spec = rec.build_scenes(self.seeded)["propose"]
            prop_els = [
                {"key": "director-timeline", "rect": [900, 100, 360, 500]},
                {"key": "agent-prefs", "rect": [1004, 859, 28, 28]},
                {"key": "timeline-msg-1", "rect": [910, 120, 320, 60]},
                {"key": "timeline-msg-2", "rect": [910, 190, 320, 200]},
                {"key": f"proposal-{fix.DEFAULT_CALL_ID}", "rect": [910, 210, 320, 160]},
                {"key": f"proposal-approve-{fix.DEFAULT_CALL_ID}", "rect": [920, 310, 120, 36]},
                {"key": f"proposal-reject-{fix.DEFAULT_CALL_ID}", "rect": [1050, 310, 120, 36]},
                {"key": f"proposal-toggle-{fix.DEFAULT_CALL_ID}", "rect": [1190, 220, 26, 26]},
            ]
            rec.verify_scene(
                prop_spec,
                prop_els,
                png_path=png,
                scale=1,
                requests_delta=[
                    {
                        "path": "/v1/chat/completions",
                        "has_tools": True,
                        "tool_names": ["draft_nodes"],
                        "ref_ids": [1],
                    }
                ],
                script_id=1,
            )
            with self.assertRaises(AssertionError):
                rec.verify_scene(
                    prop_spec,
                    prop_els,
                    png_path=png,
                    scale=1,
                    requests_delta=[
                        {
                            "path": "/v1/chat/completions",
                            "has_tools": True,
                            "tool_names": ["draft_nodes"],
                            "ref_ids": [],
                        }
                    ],
                    script_id=1,
                )

            # Chat scene catches clipped prefs toggle and legacy mode keys.
            chat_spec = rec.build_scenes(self.seeded)["chat"]
            chat_els = [
                {"key": "assistant", "rect": [958, 280, 400, 640]},
                {"key": "agent-attach", "rect": [974, 859, 28, 28]},
                {"key": "agent-prefs", "rect": [1004, 859, 28, 28]},
                {"key": "agent-skill", "rect": [1034, 859, 28, 28]},
                {"key": "agent-mention", "rect": [1064, 859, 28, 28]},
                {"key": "director-prefs", "rect": [966, 590, 312, 186]},
                {"key": "director-model-picker", "rect": [1098, 859, 206, 28]},
                {"key": "director-scope-images", "rect": [974, 622, 296, 40]},
                {"key": "director-scope-tools", "rect": [974, 666, 296, 40]},
                {"key": "director-scope-summary", "rect": [978, 752, 296, 14]},
                {"key": "agent-options", "rect": [974, 714, 296, 34]},
                {"key": "director-input", "rect": [980, 782, 356, 70]},
                {"key": "director-send", "rect": [1312, 858, 30, 30]},
            ]
            rec.verify_scene(chat_spec, chat_els, png_path=png, scale=1, requests_delta=[])
            clipped_tool = [
                dict(e, rect=[974, 790, 296, 40]) if e["key"] == "director-scope-tools" else e
                for e in chat_els
            ]
            with self.assertRaises(AssertionError):
                rec.verify_scene(chat_spec, clipped_tool, png_path=png, scale=1, requests_delta=[])
            with self.assertRaises(AssertionError):
                rec.verify_scene(
                    chat_spec,
                    chat_els + [{"key": "director-mode-chat", "rect": [980, 300, 60, 24]}],
                    png_path=png,
                    scale=1,
                    requests_delta=[],
                )

            # History scene verifies pure threads, real switch text, and active highlight.
            hist_spec = rec.build_scenes(self.seeded, history_thread_ids=[11, 12])["history"]
            hist_els = [
                {"key": "assistant", "rect": [958, 280, 400, 640]},
                {"key": "list-conversations", "rect": [966, 289, 160, 30]},
                {"key": "director-timeline", "rect": [974, 330, 368, 430]},
                {"key": "timeline-msg-1", "rect": [980, 340, 260, 40], "path": "#0/assistant/director-timeline/timeline-msg-1"},
                {"key": "timeline-msg-2", "rect": [980, 390, 300, 60], "path": "#0/assistant/director-timeline/timeline-msg-2"},
                {"text": rec.HISTORY_PROMPTS[0], "path": "#0/assistant/director-timeline/timeline-msg-1/t"},
                {"key": "director-history", "rect": [970, 324, 312, 174]},
                {"key": "director-history-search", "rect": [986, 368, 280, 26]},
                {"key": "director-history-back", "rect": [1246, 331, 28, 28]},
                {"key": "director-thread-11", "rect": [978, 398, 296, 46], "fill": "#2d2d30ff"},
                {"key": "director-thread-12", "rect": [978, 444, 296, 46], "fill": "#00000000"},
            ]
            rec.verify_scene(hist_spec, hist_els, png_path=png, scale=1, requests_delta=[])
            for bad_hist in (
                hist_els + [{"key": "history-tab-threads", "rect": [980, 350, 80, 24]}],
                [e for e in hist_els if e.get("text") != rec.HISTORY_PROMPTS[0]],
                hist_els + [{"text": rec.HISTORY_PROMPTS[1], "path": "#0/assistant/director-timeline/timeline-msg-9/t"}],
                [dict(e, fill="#00000000") if e.get("key") == "director-thread-11" else e for e in hist_els],
            ):
                with self.assertRaises(AssertionError):
                    rec.verify_scene(hist_spec, bad_hist, png_path=png, scale=1, requests_delta=[])

    def test_verify_approved_state(self) -> None:
        good_state = {
            "total": 8,
            "nodes": [
                {"node_id": 7, "title": fix.DRAFT_TITLES[0], "inputs": [1]},
                {"node_id": 8, "title": fix.DRAFT_TITLES[1], "inputs": [1]},
            ],
        }
        with mock.patch.object(fix, "read_canvas_state", return_value=good_state):
            res = rec._verify_approved_state(Path("b"), Path("f"), Path("h"), Path("p"), self.seeded)
            self.assertEqual(res["total_nodes"], 8)
        bad_link = {
            "total": 8,
            "nodes": [
                {"node_id": 7, "title": fix.DRAFT_TITLES[0], "inputs": []},
                {"node_id": 8, "title": fix.DRAFT_TITLES[1], "inputs": [1]},
            ],
        }
        with mock.patch.object(fix, "read_canvas_state", return_value=bad_link):
            with self.assertRaises(AssertionError):
                rec._verify_approved_state(Path("b"), Path("f"), Path("h"), Path("p"), self.seeded)


if __name__ == "__main__":
    unittest.main()
