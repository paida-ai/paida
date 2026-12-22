"""Window-level interaction contracts. Run with a Rune --features record executable."""

import re
import runpy
from pathlib import Path

review = runpy.run_path(str(Path(__file__).with_name("check-canvas.py")))
replay = review["replay"]
row = review["bykey"]
action = review["action"]
press = review["press"]
tap = review["tap"]
paste = review["paste"]
drag = review["drag"]
has = review["has"]
labels = review["labels"]


def move(t, x, y):
    return tap(t, x, y, type="move")


def foundation():
    left, middle, right, reverse, restored = replay(
        [action(0.2, "side-toggle"), action(0.74, "side-toggle")],
        [0.1, 0.38, 0.65, 0.93, 1.19],
    )
    widths = [
        row(frame, "home-view")["rect"][0]
        for frame in (left, middle, right, reverse, restored)
    ]
    assert (
        widths[0] == widths[4] == 260
        and widths[2] == 64
        and 64 < widths[1] < 260
        and 64 < widths[3] < 260
    ), widths
    print("OK  sidebar has a moving boundary on both legs")


def shelf():
    middle, left, closed = replay(
        [action(0.15, "open-assets"), action(0.76, "library-close")],
        [0.31, 0.6, 1.24],
        scene="empty",
    )
    has(left, "library-search")
    assert 0 < row(middle, "board-space-4")["rect"][0] < 320
    assert row(left, "board-space-4")["rect"][0] == 320
    assert row(closed, "board-space-4")["rect"][0] == 0
    print("OK  project asset management stays inside the canvas window")


def launcher():
    for k, mode in enumerate(["image", "video"]):
        [p] = replay([action(0.2, f"quick-{k}")], [0.62])
        has(p, "generate-" + mode)
        has(p, "creation-brief")
        assert not row(p, "empty-canvas")
    print("OK  independent image and video pages")


def preferences():
    [p] = replay([action(0.2, "nav-config")], [0.65])
    has(p, "provider-search")
    has(p, "provider-address")
    assert row(p, "app-popup")["rect"][2] > 960
    print("OK  large settings workspace")


def columns():
    events = [
        tap(0.2, 560, 193, button="secondary"),
        move(0.68, 635, 216),
        move(1.2, 833, 562),
        move(1.61, 945, 572),
        move(1.69, 980, 576),
        press(2.27, "Left"),
        press(2.58, "Escape"),
        press(2.91, "Escape"),
    ]
    parent, child, deep, cross, back, first, done = replay(
        events, [0.49, 0.99, 1.47, 2.04, 2.47, 2.78, 3.24], scene="empty"
    )
    for scene in [parent, child, deep, cross, back, first]:
        assert row(scene, "menu-panel-0")["rect"] == [560, 193, 200, 348]
    assert row(child, "menu-panel-1")["rect"] == [764, 193, 200, 516]
    for frame in [deep, cross]:
        for title in ("相机", "配色", "风格", "运镜"):
            assert title in labels(frame)
        has(frame, "menu-panel-2")
    assert not row(back, "menu-panel-2")
    has(back, "menu-panel-1")
    assert not row(first, "menu-panel-1")
    has(done, "empty-canvas")
    assert not row(done, "node-pick-0")
    print("OK  parent stays put, pointer crosses to third level, keyboard steps back")


def small_menu():
    for size in ["900x600", "1110x680", "1370x932"]:
        w, h = map(int, size.split("x"))
        first, second, final = replay(
            [
                tap(0.15, w - 33, h - 107, button="secondary"),
                press(0.46, "Right"),
                press(0.81, "Escape"),
                press(1.03, "Escape"),
                tap(1.42, w - 33, h - 107),
                tap(1.57, w - 33, h - 107),
            ],
            [0.35, 0.68, 1.95],
            size=size,
            scene="empty",
            theme="light",
        )
        assert row(first, "menu-panel-0")
        assert (
            row(second, "menu-panel-1")["rect"][0]
            < row(second, "menu-panel-0")["rect"][0]
        )
        for frame in [first, second, final]:
            panes = [
                e["rect"] for e in frame if e.get("key", "").startswith("menu-panel-")
            ]
            for x, y, a, b in panes:
                assert x >= 0 and x + a <= w and y >= 44 and y + b <= h, (
                    size,
                    [x, y, a, b],
                )
        has(final, "menu-item-14")
        if size == "1370x932":
            assert row(final, "menu-panel-0")["rect"][3] == 644
    print("OK  narrow and wide windows, left expansion, complete double-click menu")


def table():
    [created, unmade] = replay(
        [
            tap(0.17, 530, 216),
            tap(0.33, 530, 216),
            action(0.77, "menu-item-5"),
            paste(1.12, "车窗"),
            tap(1.41, 97, 703),
            press(1.8, "z", cmd=True),
        ],
        [1.29, 2.13],
        scene="empty",
    )
    has(created, "edit-cell-0-4")
    assert "车窗" in labels(created)
    has(unmade, "empty-canvas")
    print("OK  create an editable table at the menu anchor, undo it")


def transitions():
    events = [
        action(0.2, "agent-on"),
        move(0.9, 946, 476),
        move(1.27, 851, 651),
        action(1.72, "agent-close"),
        action(2.36, "open-assets"),
        drag(2.96, "library-splitter", 42, 0),
        tap(3.53, 773, 330),
        tap(3.69, 773, 330),
        action(4.08, "menu-item-1"),
    ]
    start, opening, opened, hov, exit_area, closing, closed, drawer, positioned = (
        replay(
            events, [0.07, 0.37, 0.8, 1.17, 1.57, 1.91, 2.21, 3.4, 4.55], scene="empty"
        )
    )
    assert not row(start, "assistant")
    assert (
        row(opened, "assistant")["rect"][0]
        < row(opening, "assistant")["rect"][0]
        < 1370
    )
    assert (
        row(opened, "assistant")["rect"][0]
        < row(closing, "assistant")["rect"][0]
        < 1370
    )
    has(hov, "split-grip-1")
    assert not row(exit_area, "split-grip-1")
    assert not row(closed, "assistant")
    x = row(drawer, "board-space-4")["rect"][0]
    assert 360 < x < 364, x
    assert review["middle"](positioned, "node-pick-0") == (773, 330), review["middle"](
        positioned, "node-pick-0"
    )
    print(
        "OK  smooth assistant, short grip only on hover, resized drawer keeps insertion coordinates"
    )


def hints():
    left, blank, tip, clean, again = replay(
        [
            move(0.2, 35, 310),
            move(0.73, 726, 314),
            action(1.21, "agent-on"),
            move(1.95, 1058, 831),
            move(2.94, 787, 388),
            action(3.44, "composer-2"),
            action(3.96, "approval-mode-1"),
            move(4.27, 1058, 831),
        ],
        [0.59, 1.07, 2.72, 3.34, 5.02],
        scene="empty",
    )
    for i in range(11):
        has(left, f"palette-label-{i}")
    assert not row(blank, "palette-hints")
    assert "请求批准" in labels(tip)
    assert "仅讨论" in labels(again)
    assert not row(clean, "action-hint")
    print(
        "OK  grouped toolbar guidance, approval tooltip changes with the active permission"
    )


def theme_switch():
    for platform in ["dark", "light"]:
        before, day, night, back, closed = replay(
            [
                action(0.17, "quick-action-2"),
                action(0.67, "pref-section-4"),
                action(0.98, "appearance-day"),
                action(1.49, "appearance-night"),
                action(2.14, "appearance-system"),
                action(2.69, "dismiss-modal"),
            ],
            [0.05, 1.31, 1.82, 2.45, 3.11],
            scene="empty",
            theme=platform,
        )

        def bg(page):
            return row(page, "board-space-4")["fill"]

        assert bg(day) == "#f2f2f2ff" and bg(night) == "#0f0f0fff", (bg(day), bg(night))
        assert (
            bg(before)
            == bg(back)
            == bg(closed)
            == bg(day if platform == "light" else night)
        )
        assert row(day, "window-tabs")["fill"] == "#ffffffff"
        assert row(night, "window-tabs")["fill"] == "#171717ff"
        assert not row(closed, "app-popup")
    print(
        "OK  system appearance, explicit day and night, return to system, both platform palettes"
    )


def drafts():
    plan, second, returned, ready, output = replay(
        [
            action(0.16, "quick-0"),
            action(0.52, "idea-try-0"),
            action(0.9, "creation-send"),
            action(1.3, "trial-confirm"),
            action(1.64, "creation-Kind"),
            action(2.03, "entry-Kind-1"),
            action(2.32, "creation-brief"),
            paste(2.53, "雨夜的列车"),
            action(3.18, "tab-Generate(Image)"),
            action(4.98, "creation-take-1"),
            action(5.42, "creation-to-board"),
            action(5.74, "entry-Target-0"),
        ],
        [1.11, 2.92, 3.58, 4.79, 6.07],
    )
    has(plan, "trial-confirm")
    has(second, "generate-video")
    assert "雨夜的列车" in labels(second)
    has(returned, "generate-image")
    assert "雨夜的列车" not in labels(returned)
    for i in range(4):
        has(ready, "creation-take-" + str(i))
    has(output, "compare-node-13")
    has(output, "tab-Generate(Video)")
    print(
        "OK  background image results survive a video draft and enter the chosen canvas as versions"
    )


def config():
    invalid, new, ok, appearance = replay(
        [
            action(0.28, "provider-address"),
            press(0.61, "a", cmd=True),
            paste(0.89, "invalid"),
            action(1.13, "provider-save"),
            action(1.45, "add-provider"),
            action(1.76, "profile-pick-3"),
            action(2.18, "provider-save"),
            action(2.57, "pref-section-4"),
        ],
        [1.31, 2.03, 2.4, 2.81],
        scene="services",
    )
    assert "已保存到本次预览" not in labels(invalid)
    assert "草稿" in labels(new)
    assert "已保存到本次预览" in labels(ok)
    has(appearance, "appearance-system")
    has(appearance, "appearance-night")
    print(
        "OK  invalid endpoint rejected, create provider from template, save to session only"
    )


def long_text():
    forms = replay(
        [
            action(0.3, "choose-provider-2"),
            action(0.65, "provider-extra"),
            tap(1.35, 720, 664, type="wheel", dy=-2500, dx=0),
        ],
        [1.12, 1.95],
        scene="services",
        size="1370x932",
    )
    head, tail = forms
    assert row(head, "json-viewport-2")["rect"] == row(tail, "json-viewport-2")["rect"]

    def bottom(page, key):
        bounds = row(page, key)["rect"]
        return bounds[1] + bounds[3]

    assert abs(bottom(tail, "provider-json") - bottom(tail, "json-viewport-2")) < 2
    assert bottom(head, "provider-json") > bottom(tail, "provider-json") + 256
    assert bottom(tail, "json-viewport-2") < row(tail, "provider-default-0")["rect"][1]
    assert row(tail, "provider-save")["rect"] == row(head, "provider-save")["rect"]
    text = "\n".join(f"第 {i} 镜，保持视线和光影。" for i in range(20))
    last, moved = replay(
        [
            action(0.2, "canvas-2"),
            paste(0.62, text),
            tap(1.4, 550, 650, type="wheel", dy=185, dx=0, precise=True),
        ],
        [1.15, 1.95],
        scene="empty",
        size="1370x932",
    )
    assert row(last, "node-pick-0")["rect"] == row(moved, "node-pick-0")["rect"]
    assert (
        row(last, "node-prompt-0")["rect"][1] + 120
        < row(moved, "node-prompt-0")["rect"][1]
    )
    print("OK  JSON and long prompts scroll independently without covering controls")


def token_boundary():
    inline = re.compile(r"0x[0-9a-fA-F]{6,8}\b|Color::(?!TRANSPARENT\b)\w+")
    components = list(Path(__file__).parent.glob("*.rs"))
    for file in components:
        for n, line in enumerate(file.read_text(encoding="utf8").splitlines(), 1):
            if (
                file.name == "appearance.rs"
                and "Color::srgb(tone.resolve(dark()))" in line
            ):
                continue
            assert not inline.search(line), (
                f"{file.name}:{n}: use a semantic swatch from ui/tokens"
            )
    print(f"OK  {len(components)} Rust files, all widget colors resolve through tokens")


def run():
    failures = []
    for test in (
        foundation,
        shelf,
        launcher,
        preferences,
        columns,
        small_menu,
        table,
        transitions,
        hints,
        theme_switch,
        drafts,
        config,
        long_text,
        token_boundary,
    ):
        try:
            test()
        except (AssertionError, RuntimeError, KeyError) as failure:
            failures.append((test.__name__, str(failure)[-240:]))
    assert not failures, failures


if __name__ == "__main__":
    run()
