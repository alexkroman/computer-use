#!/usr/bin/env python3
"""Builds the click-accuracy sets from public grounding benchmarks.

Reads OSWorld-G (a clone of xlang-ai/OSWorld-G), ScreenSpot-v2 and
ScreenSpot-Pro (their Hugging Face datasets) and writes one manifest per
source plus a mixed `quick` set, all in one format:

    {"id", "source", "group", "image", "instruction",
     "kind": "box" | "polygon" | "refusal", "box": [x1, y1, x2, y2],
     "polygon": [x, y, ...], "size": [w, h]}

Coordinates are pixels of the original image. Images are copied (or, for
ScreenSpot-Pro, downloaded) into `data/`, which is not committed.

    python3 -I evals/grounding/prepare.py --src ~/bench-src

`--src` holds `osworld-g/` (the clone), `screenspot-v2/` (the three
annotation files and `images.zip`) and `screenspot-pro/annotations/`.
"""
import argparse
import json
import random
import shutil
import subprocess
import urllib.parse
import zipfile
from pathlib import Path

HERE = Path(__file__).resolve().parent
DATA = HERE / "data"
SEED = 20261215
PRO_URL = "https://huggingface.co/datasets/likaixin/ScreenSpot-Pro/resolve/main/images/"


def osworld_g(src):
    root = src / "osworld-g" / "benchmark"
    classes = {}
    for name, rows in json.load(open(root / "classification_result.json"))["classified"].items():
        for row in rows:
            classes.setdefault(row["id"], name)
    refined = {r["id"]: r["instruction"] for r in json.load(open(root / "OSWorld-G_refined.json"))}
    out = []
    for row in json.load(open(root / "OSWorld-G.json")):
        item = {
            "id": row["id"],
            "source": "osworld-g",
            "group": classes.get(row["id"], "other"),
            "image": f"osworld-g/{row['image_path']}",
            "instruction": row["instruction"],
            "refined": refined.get(row["id"]),
            "size": row["image_size"],
        }
        coords = row["box_coordinates"]
        if row["box_type"] == "bbox":
            x, y, w, h = coords
            item.update(kind="box", box=[x, y, x + w, y + h])
        elif row["box_type"] == "polygon":
            item.update(kind="polygon", polygon=coords)
        else:
            item.update(kind="refusal")
        out.append(item)
        target = DATA / item["image"]
        if not target.exists():
            target.parent.mkdir(parents=True, exist_ok=True)
            shutil.copy(root / "images" / row["image_path"], target)
    return out


def screenspot_v2(src):
    root = src / "screenspot-v2"
    archive = zipfile.ZipFile(root / "images.zip")
    out = []
    for split in ("desktop", "web"):  # mobile screens are not what this agent drives
        for i, row in enumerate(json.load(open(root / f"screenspot_{split}_v2.json"))):
            x, y, w, h = row["bbox"]
            image = f"screenspot-v2/{row['img_filename']}"
            out.append({
                "id": f"ssv2-{split}-{i}",
                "source": "screenspot-v2",
                "group": f"{split}/{row['data_type']}",
                "platform": row.get("data_source"),
                "image": image,
                "instruction": row["instruction"],
                "kind": "box",
                "box": [x, y, x + w, y + h],
            })
            target = DATA / image
            if not target.exists():
                target.parent.mkdir(parents=True, exist_ok=True)
                target.write_bytes(archive.read(f"screenspotv2_image/{row['img_filename']}"))
    return out


def screenspot_pro(src):
    out = []
    for path in sorted((src / "screenspot-pro" / "annotations").glob("*.json")):
        for row in json.load(open(path)):
            out.append({
                "id": row["id"],
                "source": "screenspot-pro",
                "group": f"{row['group']}/{row['ui_type']}",
                "platform": row["platform"],
                "application": row["application"],
                "image": f"screenspot-pro/{row['img_filename']}",
                "instruction": row["instruction"],
                "kind": "box",
                "box": row["bbox"],
                "size": row["img_size"],
            })
    return out


def stratified(items, count, rng):
    """`count` items spread evenly over the groups, the same every run."""
    groups = {}
    for item in items:
        groups.setdefault(item["group"], []).append(item)
    for members in groups.values():
        rng.shuffle(members)
    picked = []
    while len(picked) < count and any(groups.values()):
        for name in sorted(groups):
            if groups[name] and len(picked) < count:
                picked.append(groups[name].pop())
    return picked


def fetch_pro_images(items):
    for item in items:
        target = DATA / item["image"]
        if target.exists():
            continue
        target.parent.mkdir(parents=True, exist_ok=True)
        name = item["image"].split("/", 1)[1]
        subprocess.run(["curl", "-sSfL", "--max-time", "300", "-o", str(target), PRO_URL + urllib.parse.quote(name)], check=True)


def write(name, items):
    with open(HERE / f"{name}.jsonl", "w") as f:
        for item in items:
            f.write(json.dumps(item, ensure_ascii=False) + "\n")
    print(f"{name}: {len(items)} items")


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--src", type=Path, required=True)
    parser.add_argument("--pro-sample", type=int, default=300)
    args = parser.parse_args()
    rng = random.Random(SEED)

    g = osworld_g(args.src)
    v2 = screenspot_v2(args.src)
    # ScreenSpot-Pro screenshots are 4K-and-up PNGs (several GB in all), so
    # the committed set is a stratified sample rather than all 1,581.
    pro = stratified(screenspot_pro(args.src), args.pro_sample, rng)
    fetch_pro_images(pro)
    write("osworld-g", g)
    write("screenspot-v2", v2)
    write("screenspot-pro", pro)
    quick = stratified(g, 80, rng) + stratified(v2, 60, rng) + stratified(pro, 60, rng)
    write("quick", quick)


if __name__ == "__main__":
    main()
