#!/usr/bin/env python3
"""Measures what the public computer-use benchmarks ask for.

Reads only their task and annotation files (never their screenshots, and
no model is run on them) and writes `profile.json`: the distributions that
this repository's own grounding set and tasks are built to match, and that
`evals/reference/check_alignment.py` compares them against.

    python3 -I evals/reference/profile.py --src ~/bench-src

`--src` holds clones of xlang-ai/OSWorld (`osworld`), xlang-ai/OSWorld-G
(`osworld-g`), showlab/macosworld, microsoft/WindowsAgentArena, and the
ScreenSpot-v2 / ScreenSpot-Pro annotation files.
"""

import argparse
import collections
import glob
import json
import statistics
from pathlib import Path

HERE = Path(__file__).resolve().parent

# Target size as a share of the screen's longer edge: what decides how hard
# a click is once the screenshot has been scaled for the model.
SIZE_EDGES = [0.0, 0.01, 0.02, 0.04, 0.08, 0.16, 1.01]
SIZE_NAMES = ["<1%", "1-2%", "2-4%", "4-8%", "8-16%", ">16%"]


def share(counter):
    total = sum(counter.values()) or 1
    return {k: round(v / total, 4) for k, v in sorted(counter.items(), key=lambda kv: -kv[1])}


def size_bucket(short_side, long_edge):
    ratio = short_side / long_edge
    for name, low, high in zip(SIZE_NAMES, SIZE_EDGES, SIZE_EDGES[1:], strict=False):
        if low <= ratio < high:
            return name
    return SIZE_NAMES[-1]


def words(text):
    return len(text.split())


def summary(values):
    values = sorted(values)
    if not values:
        return {}

    def pick(q):
        return values[min(len(values) - 1, int(q * len(values)))]

    return {"median": pick(0.5), "p10": pick(0.1), "p90": pick(0.9), "mean": round(statistics.mean(values), 2)}


def grounding(src):
    out = {}

    rows = json.load(open(src / "osworld-g/benchmark/OSWorld-G.json"))
    classes = {}
    for name, members in json.load(open(src / "osworld-g/benchmark/classification_result.json"))["classified"].items():
        for row in members:
            classes.setdefault(row["id"], name)
    sizes, kinds, res, types, lengths = *(collections.Counter() for _ in range(4)), []
    for row in rows:
        w, h = row["image_size"]
        res[f"{w}x{h}"] += 1
        kinds[classes.get(row["id"], "other")] += 1
        lengths.append(words(row["instruction"]))
        for t in row.get("GUI_types", []):
            types[t] += 1
        if row["box_type"] == "bbox":
            sizes[size_bucket(min(row["box_coordinates"][2:]), max(w, h))] += 1
    out["osworld-g"] = {
        "items": len(rows),
        "resolution": share(res),
        "category": share(kinds),
        "target_size": share(sizes),
        "element_types": share(types),
        "instruction_words": summary(lengths),
        "refusal_share": round(sum(r["box_type"] == "refusal" for r in rows) / len(rows), 4),
    }

    rows = []
    for path in sorted((src / "screenspot-pro/annotations").glob("*.json")):
        rows += json.load(open(path))
    sizes, res, kinds, plat, group, lengths = *(collections.Counter() for _ in range(5)), []
    for row in rows:
        w, h = row["img_size"]
        x1, y1, x2, y2 = row["bbox"]
        res["4K and up" if max(w, h) >= 3800 else "2.5K-4K" if max(w, h) >= 2500 else "under 2.5K"] += 1
        sizes[size_bucket(min(x2 - x1, y2 - y1), max(w, h))] += 1
        kinds[row["ui_type"]] += 1
        plat[row["platform"]] += 1
        group[row["group"]] += 1
        lengths.append(words(row["instruction"]))
    out["screenspot-pro"] = {
        "items": len(rows),
        "resolution": share(res),
        "ui_type": share(kinds),
        "platform": share(plat),
        "app_group": share(group),
        "target_size": share(sizes),
        "instruction_words": summary(lengths),
    }

    kinds, plat, lengths, n = collections.Counter(), collections.Counter(), [], 0
    for split in ("desktop", "web", "mobile"):
        for row in json.load(open(src / f"screenspot-v2/screenspot_{split}_v2.json")):
            n += 1
            kinds[f"{split}/{row['data_type']}"] += 1
            plat[row.get("data_source", "?")] += 1
            lengths.append(words(row["instruction"]))
    # ScreenSpot-v2's annotations carry no image size, so no target-size
    # profile: it is the easy end of the range in any case.
    out["screenspot-v2"] = {"items": n, "split": share(kinds), "platform": share(plat), "instruction_words": summary(lengths)}
    return out


CHECKER_FAMILY = [
    ("infeasible", ["infeasible"]),
    ("spreadsheet content/format", ["compare_table", "compare_csv", "compare_conference"]),
    (
        "document content/format",
        [
            "docx",
            "compare_text_file",
            "diff_text_file",
            "compare_line_spacing",
            "is_first_line",
            "has_page_numbers",
            "contains_page_break",
            "check_tabstops",
            "evaluate_",
            "compare_font",
            "compare_subscript",
            "compare_numbered",
            "compare_highlighted",
            "compare_init",
            "compare_references",
            "compare_unique",
            "check_highlighted",
            "find_default_font",
            "compare_contains_image",
            "compare_insert_equation",
            "check_italic",
        ],
    ),
    (
        "slides content/format",
        [
            "pptx",
            "slide",
            "presenter",
            "check_transition",
            "check_auto_saving",
            "check_image_stretch",
            "check_left_panel",
            "check_page_number",
        ],
    ),
    (
        "pdf/image/media file",
        [
            "pdf",
            "image",
            "audio",
            "mp3",
            "video",
            "structure_sim",
            "saturation",
            "brightness",
            "contrast",
            "palette",
            "green_background",
            "triangle",
            "sharper",
            "resize",
            "textbox",
            "file_exists",
            "check_qt",
            "is_vlc",
            "check_global_key",
            "check_one_instance",
        ],
    ),
    (
        "app or OS setting",
        [
            "settings",
            "config",
            "prefs",
            "gnome",
            "moved",
            "check_json",
            "is_extension",
            "check_thunderbird",
            "check_enabled_experiments",
            "is_cookie",
            "check_font_size",
            "is_added_to_steam",
            "is_in_vm",
            "check_python_file",
            "is_utc",
            "check_history",
            "is_shortcut",
            "check_html",
            "compare_python",
            "compare_zip",
            "compare_archive",
            "compare_answer",
            "is_expected_installed",
        ],
    ),
    ("browser state", ["url", "tab", "bookmark", "search", "is_expected", "check_direct_json_object", "is_gold_text"]),
    (
        "generic text/list match",
        [
            "exact_match",
            "check_include_exclude",
            "check_list",
            "fuzzy",
            "literal_match",
            "match_in_list",
            "is_in_list",
            "check_accessibility_tree",
            "run_sqlite3",
            "check_csv",
            "compare_htmls",
            "compare_epub",
            "check_line_number",
            "compare_result_files",
        ],
    ),
]


def checker_family(func):
    for family, needles in CHECKER_FAMILY:
        if any(n in func for n in needles):
            return family
    return "other"


def osworld_tasks(src):
    root = src / "osworld/evaluation_examples"
    listed = json.load(open(root / "test_all.json"))
    domains, families, setup, apps, lengths = *(collections.Counter() for _ in range(4)), []
    setup_steps, infeasible, multi_metric, starts_with_file, needs_answer = [], 0, 0, 0, 0
    for domain, ids in listed.items():
        for task_id in ids:
            task = json.load(open(root / "examples" / domain / f"{task_id}.json"))
            domains[domain] += 1
            lengths.append(words(task["instruction"]))
            config = task.get("config", [])
            setup_steps.append(len(config))
            for step in config:
                setup[step["type"]] += 1
            starts_with_file += any(s["type"] in ("download", "open") for s in config)
            for app in task.get("related_apps", []):
                apps[app] += 1
            funcs = task["evaluator"]["func"]
            funcs = funcs if isinstance(funcs, list) else [funcs]
            multi_metric += len(funcs) > 1
            infeasible += funcs == ["infeasible"]
            for func in funcs:
                families[checker_family(func)] += 1
            results = task["evaluator"].get("result") or []
            results = results if isinstance(results, list) else [results]
            needs_answer += any(isinstance(r, dict) and r.get("type") in ("vm_terminal_output", "answer") for r in results)
    n = sum(domains.values())
    return {
        "tasks": n,
        "domain": share(domains),
        "checker_family": share(families),
        "setup_step_types": share(setup),
        "related_apps": share(apps),
        "instruction_words": summary(lengths),
        "setup_steps": summary(setup_steps),
        "infeasible_share": round(infeasible / n, 4),
        "multi_checker_share": round(multi_metric / n, 4),
        "starts_from_a_file_share": round(starts_with_file / n, 4),
    }


def other_suites(src):
    out = {}
    mac = collections.Counter()
    lengths = []
    for path in glob.glob(str(src / "macosworld/tasks/*/*.json")):
        task = json.load(open(path))
        mac[Path(path).parent.name] += 1
        text = task.get("task", {})
        text = text.get("en") if isinstance(text, dict) else text
        if isinstance(text, str):
            lengths.append(words(text))
    out["macosworld"] = {"tasks": sum(mac.values()), "category": share(mac), "instruction_words": summary(lengths)}
    win = collections.Counter()
    lengths = []
    root = src / "windowsagentarena/src/win-arena-container/client/evaluation_examples_windows/examples"
    for path in glob.glob(str(root / "*/*.json")):
        win[Path(path).parent.name] += 1
        lengths.append(words(json.load(open(path)).get("instruction", "")))
    out["windowsagentarena"] = {"tasks": sum(win.values()), "domain": share(win), "instruction_words": summary(lengths)}
    return out


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--src", type=Path, required=True)
    args = parser.parse_args()
    profile = {"grounding": grounding(args.src), "osworld": osworld_tasks(args.src), **other_suites(args.src)}
    (HERE / "profile.json").write_text(json.dumps(profile, indent=2) + "\n")
    print(json.dumps(profile, indent=1))


if __name__ == "__main__":
    main()
