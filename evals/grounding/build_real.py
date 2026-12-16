#!/usr/bin/env python3
"""Turns the captures from capture_real.py into click targets.

Every named, enabled, visible control that is not covered by an open menu
or dialog can be a target; its box is the control's own extent as the
application reports it. Toolbar buttons are icons with no caption, so
finding "Freeze Panes" means recognising the icon — the kind of item the
public sets are hardest on.

    python3 -I evals/grounding/build_real.py [--per-scene 9] [--seed 11]

Writes real.jsonl, copies the screenshots into data/own/, and rewrites
suite.jsonl (the generated scenes plus these).
"""

import argparse
import json
import random
import re
import shutil
from pathlib import Path

HERE = Path(__file__).resolve().parent
RAW = HERE / "data" / "real-raw"
CLICKABLE = {
    "push button",
    "toggle button",
    "menu",
    "menu item",
    "check menu item",
    "radio menu item",
    "check box",
    "radio button",
    "combo box",
    "page tab",
    "spin button",
    "entry",
    "list item",
    "tree item",
    "slider",
    "push button menu",
}


def clean(name):
    name = re.sub(r"\s*\(.*?\)\s*$", "", name)
    return name.replace("…", "").replace("...", "").replace("_", "").strip()


def overlaps(a, b):
    return a[0] < b[2] and b[0] < a[2] and a[1] < b[3] and b[1] < a[3]


def repair_libreoffice(scene):
    """LibreOffice reports two things wrongly through the accessibility tree.
    Its menu bar appears twice (the drawn one and a shorter hidden one): keep
    the taller of each pair. And its docked toolbars are placed as if the menu
    bar had no height, so every button in them sits one menu-bar height too
    high: move those down. Found by drawing the boxes over the screenshots."""
    nodes = scene["nodes"]
    menus = [n for n in nodes if n["role"] == "menu" and n["chain"][-2:-1] == ["menu bar"]]
    if not menus:
        return
    tallest = {}
    for n in menus:
        best = tallest.get(n["name"])
        if best is None or n["box"][3] - n["box"][1] > best["box"][3] - best["box"][1]:
            tallest[n["name"]] = n
    keep = {id(n) for n in tallest.values()}
    nodes[:] = [n for n in nodes if n not in menus or id(n) in keep]
    bar_top, bar_bottom = min(n["box"][1] for n in tallest.values()), max(n["box"][3] for n in tallest.values())
    bars = [n for n in nodes if n["role"] == "tool bar"]
    wrong = [b for b in bars if b["box"][1] < bar_bottom - 2 and b["box"][1] >= bar_top - 2]
    if not wrong:
        return
    shift = bar_bottom - min(b["box"][1] for b in wrong)
    grew = True
    while grew:  # the rows stacked under the first one, and bars sharing a row
        grew = False
        for b in bars:
            if (
                b not in wrong
                and any(abs(b["box"][1] - w["box"][3]) <= 2 or abs(b["box"][1] - w["box"][1]) <= 2 for w in wrong)
                and b["box"][1] < scene["size"][1] * 0.3
            ):
                wrong.append(b)
                grew = True
    areas = [list(b["box"]) for b in wrong]
    for n in nodes:
        if "tool bar" in n["chain"] and any(
            a[0] <= n["box"][0] and n["box"][2] <= a[2] and a[1] <= n["box"][1] and n["box"][3] <= a[3] for a in areas
        ):
            n["box"] = [n["box"][0], n["box"][1] + shift, n["box"][2], n["box"][3] + shift]


def candidates(scene):
    if "soffice" in scene["command"]:
        repair_libreoffice(scene)
    nodes = [n for n in scene["nodes"] if n["role"] in CLICKABLE and n["enabled"]]
    for n in nodes:
        n["label"] = clean(n["name"])
    nodes = [n for n in nodes if 2 <= len(n["label"]) <= 38 and not n["label"].isdigit()]
    # A dialog takes the front: only what is inside it can be clicked.
    in_dialog = [n for n in nodes if any(r in ("dialog", "alert") for r in n["chain"][:-1])]
    if in_dialog:
        nodes = in_dialog
    else:
        # An open menu covers whatever is under it.
        items = [n for n in nodes if n["role"] in ("menu item", "check menu item", "radio menu item")]
        if items:
            cover = [
                min(n["box"][0] for n in items),
                min(n["box"][1] for n in items),
                max(n["box"][2] for n in items),
                max(n["box"][3] for n in items),
            ]
            nodes = [n for n in nodes if n in items or not overlaps(n["box"], cover)]
    # One answer per instruction: a label used twice on the screen is dropped.
    seen = {}
    for n in nodes:
        seen[n["label"].lower()] = seen.get(n["label"].lower(), 0) + 1
    return [n for n in nodes if seen[n["label"].lower()] == 1 and n["box"][2] - n["box"][0] < scene["size"][0] * 0.5]


def describe(node, rng):
    role, name = node["role"], node["label"]
    in_toolbar = "tool bar" in node["chain"][:-1]
    if role in ("push button", "toggle button", "push button menu") and in_toolbar:
        return "element_recognition", rng.choice(
            [f'Click the "{name}" button in the toolbar', f'Use the toolbar button for "{name}"', f"{name} (toolbar button)"]
        )
    if role in ("push button", "toggle button", "push button menu"):
        return "text_matching", f'Click the "{name}" button'
    if role == "menu":
        return "text_matching", f'Open the "{name}" menu'
    if role in ("menu item", "check menu item", "radio menu item"):
        return "text_matching", f'Choose "{name}" from the open menu'
    if role in ("check box", "radio button"):
        return "layout_understanding", f'Select the "{name}" option'
    if role == "combo box":
        return "layout_understanding", f'Open the "{name}" drop-down list'
    if role == "page tab":
        return "text_matching", f'Switch to the "{name}" tab'
    if role in ("spin button", "entry", "slider"):
        return "layout_understanding", f'Click into the "{name}" field'
    return "text_matching", f'Select "{name}" in the list'


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--per-scene", type=int, default=9)
    parser.add_argument("--seed", type=int, default=11)
    args = parser.parse_args()
    rng = random.Random(args.seed)
    scenes = [json.load(open(p)) for p in sorted(RAW.glob("*.json"))]
    usable = {s["name"]: candidates(s) for s in scenes}
    toolbar_names = sorted({n["label"] for nodes in usable.values() for n in nodes if "tool bar" in n["chain"][:-1]})
    out = []
    (HERE / "data" / "own").mkdir(parents=True, exist_ok=True)
    for scene in scenes:
        nodes = usable[scene["name"]]
        if len(nodes) < 3:
            continue
        image = f"own/real-{scene['name']}.png"
        shutil.copy(RAW / f"{scene['name']}.png", HERE / "data" / image)
        described = [(n,) + describe(n, rng) for n in nodes]
        rng.shuffle(described)
        # Icons first, up to half the scene's items; then whatever is left.
        icons = [d for d in described if d[1] == "element_recognition"][: (args.per_scene + 1) // 2]
        rest = [d for d in described if d not in icons]
        other = [d for d in rest if d[1] != "element_recognition"] + [d for d in rest if d[1] == "element_recognition"]
        chosen = icons + other[: args.per_scene - len(icons)]
        base = {"source": "own-real", "image": image, "size": scene["size"], "app": scene["name"].split("-")[0]}
        for k, (node, category, instruction) in enumerate(chosen):
            out.append(
                {
                    "id": f"real-{scene['name']}-{k}",
                    **base,
                    "group": category,
                    "instruction": instruction,
                    "kind": "box",
                    "box": node["box"],
                    "role": node["role"],
                }
            )
        present = {clean(n["name"]).lower() for n in scene["nodes"]}
        absent = [name for name in toolbar_names if name.lower() not in present]
        if absent and rng.random() < 0.09 * args.per_scene:
            out.append(
                {
                    "id": f"real-{scene['name']}-absent",
                    **base,
                    "group": "refusal",
                    "instruction": f'Click the "{rng.choice(absent)}" button in the toolbar',
                    "kind": "refusal",
                }
            )
    with open(HERE / "real.jsonl", "w") as f:
        f.writelines(json.dumps(item, ensure_ascii=False) + "\n" for item in out)
    generated = (HERE / "own.jsonl").read_text() if (HERE / "own.jsonl").exists() else ""
    (HERE / "suite.jsonl").write_text(generated + (HERE / "real.jsonl").read_text())
    groups = {}
    for item in out:
        groups[item["group"]] = groups.get(item["group"], 0) + 1
    print(f"{len(out)} items from {len(scenes)} captures", groups)


if __name__ == "__main__":
    main()
