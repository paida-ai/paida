"""Check project copy isolation, archived media, clip order and repeated reopens.

Only the supplied desktop binary and temporary, repository-seeded dramas are
used. No user projects, credentials, generation requests or live windows.
"""
from __future__ import annotations

import argparse
from dataclasses import dataclass
import hashlib
import json
from pathlib import Path
import random
import tempfile

import studio12_boards as boards
import studio12_fixture as fixture

MANIFEST = Path("episodes/ep01/canvases/main.canvas.json")
SEED = 359
BATCHES, PER_BATCH = 8, 26


def digest(path: Path) -> bytes:
    with path.open("rb") as f:
        return hashlib.file_digest(f, "sha256").digest()


def files(project: Path) -> dict[Path, bytes]:
    return {
        path.relative_to(project): digest(path)
        for path in (project / "episodes/ep01/assets").rglob("*") if path.is_file()
    }


@dataclass
class Expected:
    """An independent list model. Page IDs need not match row offsets."""

    order: list[int]
    names: dict[int, str]
    pinned: set[int]
    archived: set[int]
    active: int

    @property
    def visible(self):
        return [page for page in self.order if page not in self.archived]

    def verify(self, api):
        state = api.call("canvas_state")
        rows = state["canvases"]
        trash = state["deleted_canvases"]
        assert [r["id"] for r in rows] == self.visible
        assert [r["id"] for r in trash] == [i for i in self.order if i in self.archived]
        assert [r["id"] for r in rows if r["active"]] == [self.active]
        assert state["active_canvas"] == self.active
        for row in rows + trash:
            page = row["id"]
            assert row["name"] == self.names[page]
            assert row.get("pinned", False) == (page in self.pinned)
        # The copied sequence references the main canvas and the shot canvas.
        assert state["cut_node_ids"] == [
            clip for clip, page in ((3, 0), (13, 2)) if page not in self.archived
        ]

    def apply(self, api, rng: random.Random, serial: int):
        live = self.visible
        source = rng.choice(live)
        action = rng.choice(["new", "new", "open", "pin", "move", "hide", "restore", "rename"])
        candidates = [
            p for p in live if p != source and (p in self.pinned) == (source in self.pinned)
        ]
        if action == "restore" and self.archived:
            page = rng.choice(sorted(self.archived))
            api.call("canvas_restore", canvas_id=page)
            self.archived.remove(page)
        elif action == "hide" and len(live) > 1:
            api.call("canvas_delete", canvas_id=source, confirm_name=self.names[source])
            if self.active == source:
                index = live.index(source)
                self.active = live[index + 1] if index + 1 < len(live) else live[index - 1]
            self.archived.add(source)
            if source in self.pinned:
                self.pinned.remove(source)
                self.order.remove(source)
                self.order.append(source)
        elif action == "pin":
            api.call("canvas_pin", canvas_id=source, pinned=source not in self.pinned)
            self.order.remove(source)
            if source in self.pinned:
                self.pinned.remove(source)
                self.order.insert(len(self.pinned), source)
            else:
                self.pinned.add(source)
                self.order.insert(0, source)
        elif action == "open":
            api.call("canvas_switch", canvas_id=source)
            self.active = source
        elif action == "rename":
            new = f"改名测试 · {serial}"
            api.call("canvas_rename", canvas_id=source, name=new, expected_name=self.names[source])
            self.names[source] = new
        elif action == "move" and candidates:
            target = rng.choice(candidates)
            after = bool(rng.randrange(2))
            api.call("canvas_move", canvas_id=source, target_id=target, after=after)
            self.order.remove(source)
            self.order.insert(self.order.index(target) + int(after), source)
        else:
            new = f"临时分镜 · {serial}"
            page = api.call("canvas_create", name=new)["canvas_id"]
            assert page not in self.names
            self.names[page] = new
            self.order.append(page)
            self.active = page


def mix(binary: Path, folder: Path, copy: Path, model: Expected) -> dict:
    rng = random.Random(SEED)
    host = folder / "copy-host"
    for batch in range(BATCHES):
        with boards.connect(binary, folder, host, copy) as api:
            api.initialize()
            model.verify(api)
            for index in range(PER_BATCH):
                model.apply(api, rng, batch * PER_BATCH + index)
                model.verify(api)
            api.call("project_save")
    with boards.connect(binary, folder, host, copy, write=False) as api:
        api.initialize()
        model.verify(api)
    return dict(
        mixed_operations=BATCHES * PER_BATCH, reopen_checks=BATCHES, seed=SEED,
        final_total_pages=len(model.order), final_active=model.active,
        final_archived=len(model.archived), final_pinned=len(model.pinned),
    )


def exercise(binary: Path, folder: Path) -> dict:
    host = folder / "host"
    seeded = fixture.seed(binary, folder, host)
    source, other = boards.setup(binary, folder, host, seeded)
    sibling = boards.snapshot(binary, folder, host, other)
    assets = files(source)
    assert assets
    (source / "unreferenced.txt").write_text("not an asset", encoding="utf8")
    library = folder / "copies"
    library.mkdir()
    flags = ["--write", "--read-media", "--copy-to", str(library)]
    env = fixture.isolated_env(folder, source, host=host)
    with fixture.START([str(binary), "--mcp"], source, flags, env) as api:
        names = api.initialize()
        assert "project_duplicate" in names and "video_generate" not in names
        api.call("project_set_cut", node_ids=[13, 3])
        api.call("canvas_pin", canvas_id=1, pinned=True)
        api.call("canvas_delete", canvas_id=2, confirm_name=boards.FIRST_PAGES[2])
        api.call("project_save")
        before = api.call("canvas_state")
        assert [row["id"] for row in before["canvases"]] == [1, 0]
        assert [row["id"] for row in before["deleted_canvases"]] == [2]
        assert before["cut_node_ids"] == [3]
        api.task("project_duplicate", title="独立短剧副本")

    original = digest(source / MANIFEST)
    [copy] = library.iterdir()
    assert source != copy and not (copy / "unreferenced.txt").exists()
    book = json.loads((copy / MANIFEST).read_bytes())
    assert book["canvas_format"] == "paida.canvases.v2"
    assert book["project_title"] == "独立短剧副本" and book["cut"] == [13, 3]
    assert files(copy) == assets
    assert all(not (copy / path).samefile(source / path) for path in assets)

    copy_host = folder / "copy-host"
    with boards.connect(binary, folder, copy_host, copy) as api:
        api.initialize()
        api.call("canvas_restore", canvas_id=2)
        state = api.call("canvas_state")
        assert state["active_canvas"] == 0 and state["cut_node_ids"] == [13, 3]
        api.call("canvas_switch", canvas_id=2)
        assert api.call("canvas_state")["total"] == 3
        assert api.call("node_get", node_id=13)["main_take"] is not None
        api.call("canvas_rename", canvas_id=2, name="新镜头")
        api.call("project_set_cut", node_ids=[3, 13])
        api.call("project_save")

    updated = boards.snapshot(binary, folder, copy_host, copy)
    assert updated["cut_node_ids"] == [3, 13] and updated["canvases"][-1]["name"] == "新镜头"
    assert not updated["deleted_canvases"] and updated["active_canvas"] == 2
    names = {row["id"]: row["name"] for row in updated["canvases"]}
    report = mix(binary, folder, copy, Expected([1, 0, 2], names, {1}, set(), 2))
    for path, expected in ((source, before), (other, sibling)):
        current = boards.snapshot(binary, folder, host, path)
        for key in ("canvases", "deleted_canvases", "active_canvas", "cut_node_ids", "project_title"):
            assert current[key] == expected[key], key
    assert original == digest(source / MANIFEST)
    assert files(source) == files(copy) == assets
    report.update(
        referenced_files=len(assets), archived_nodes_restored=3, source_unchanged=True,
        independent_files=True, copy_omitted_unreferenced=True, source_active=before["active_canvas"],
        copy_active=updated["active_canvas"], source_cut=before["cut_node_ids"],
        copy_cut=updated["cut_node_ids"], source_deleted=[2], project_isolation_after_mix=True,
    )
    return report


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path)
    parser.add_argument("--evidence", type=Path)
    args = parser.parse_args()
    with tempfile.TemporaryDirectory(prefix="paida-canvas-scope-") as temp:
        report = exercise(args.binary.resolve(), Path(temp).resolve())
    if args.evidence:
        args.evidence.write_text(json.dumps(report, indent=2) + "\n", encoding="utf8")
    print("OK project copies, archived media, sequence and reopens", report)


if __name__ == "__main__":
    main()
