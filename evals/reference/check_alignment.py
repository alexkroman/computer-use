#!/usr/bin/env python3
"""Compares this repository's own evals with the public benchmarks' profile.

For each property the public sets were measured on (evals/reference/
profile.json) it measures the same property of our own grounding set and
task suite, and prints both side by side with their total variation
distance (0 = same distribution, 1 = disjoint). A large distance marks a
place where a result on our evals may not carry over.

    python3 -I evals/reference/check_alignment.py [--max-distance 0.25]

Exits non-zero when a property that is meant to match is further apart
than --max-distance.
"""

import argparse
import collections
import glob
import json
import sys
from pathlib import Path

HERE = Path(__file__).resolve().parent
ROOT = HERE.parent.parent
sys.path.insert(0, str(HERE))
from profile import SIZE_NAMES, checker_family, share, size_bucket, summary, words  # noqa: E402  (needs the path set above)


def distance(a, b):
    keys = set(a) | set(b)
    return round(sum(abs(a.get(k, 0) - b.get(k, 0)) for k in keys) / 2, 3)


def table(title, ours, theirs, order=None):
    keys = order or sorted(set(ours) | set(theirs), key=lambda k: -theirs.get(k, 0))
    d = distance(ours, theirs)
    print(f"\n{title}  (distance {d})")
    print(f"  {'':34}{'ours':>8}{'public':>9}")
    for k in keys:
        print(f"  {k:34}{ours.get(k, 0):8.1%}{theirs.get(k, 0):9.1%}")
    return d


def own_grounding():
    slices = collections.defaultdict(
        lambda: {
            "size": collections.Counter(),
            "category": collections.Counter(),
            "res": collections.Counter(),
            "words": [],
            "n": 0,
            "refusal": 0,
        }
    )
    path = ROOT / "evals/grounding/own.jsonl"
    if not path.exists():
        return {}
    for line in open(path):
        item = json.loads(line)
        s = slices[item["source"]]
        s["n"] += 1
        s["words"].append(words(item["instruction"]))
        w, h = item["size"]
        s["res"][f"{w}x{h}"] += 1
        if item["kind"] == "refusal":
            s["refusal"] += 1
            continue
        s["category"][item["group"]] += 1
        x1, y1, x2, y2 = item["box"]
        s["size"][size_bucket(min(x2 - x1, y2 - y1), max(w, h))] += 1
    return slices


def own_tasks():
    domains, families, lengths = collections.Counter(), collections.Counter(), []
    infeasible = starts = multi = n = 0
    for path in glob.glob(str(ROOT / "tasks/*/*.json")):
        task = json.load(open(path))
        n += 1
        domains[Path(path).parent.name] += 1
        lengths.append(words(task["instruction"]))
        funcs = task["evaluator"]["func"]
        funcs = funcs if isinstance(funcs, list) else [funcs]
        infeasible += funcs == ["infeasible"]
        multi += len(funcs) > 1
        starts += any(s["type"] in ("download", "open", "copy_fixture", "write_file") for s in task.get("config", []))
        for func in funcs:
            families[task.get("checker_family") or checker_family(func)] += 1
    return {
        "n": n,
        "domain": share(domains),
        "family": share(families),
        "words": summary(lengths),
        "infeasible": infeasible / max(n, 1),
        "starts": starts / max(n, 1),
        "multi": multi / max(n, 1),
    }


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--max-distance", type=float, default=0.25)
    args = parser.parse_args()
    public = json.load(open(HERE / "profile.json"))
    worst = []

    ours = own_grounding()
    pairs = [("own-std", "osworld-g"), ("own-hidpi", "screenspot-pro")]
    for mine, theirs in pairs:
        if mine not in ours:
            continue
        s, ref = ours[mine], public["grounding"][theirs]
        d = table(f"GROUNDING target size, {mine} vs {theirs}", share(s["size"]), ref["target_size"], SIZE_NAMES)
        worst.append((d, f"{mine} target size"))
        if "category" in ref:
            reference = {k: v for k, v in ref["category"].items() if k != "refusal"}
            total = sum(reference.values())
            d = table(
                f"GROUNDING instruction category, {mine} vs {theirs}", share(s["category"]), {k: v / total for k, v in reference.items()}
            )
            worst.append((d, f"{mine} category"))
            print(f"  refusal share: ours {s['refusal'] / s['n']:.1%}, public {ref['refusal_share']:.1%}")
        print(f"  instruction words: ours {summary(s['words'])}, public {ref['instruction_words']}")
        print(f"  resolutions (ours): {dict(share(s['res']))}")

    tasks = own_tasks()
    ref = public["osworld"]
    print(f"\nTASKS: ours {tasks['n']}, OSWorld {ref['tasks']}")
    d = table("TASK checker family, ours vs OSWorld", tasks["family"], ref["checker_family"])
    worst.append((d, "task checker family"))
    table("TASK domain, ours vs OSWorld (names differ where apps differ)", tasks["domain"], ref["domain"])
    print(f"\n  instruction words: ours {tasks['words']}, OSWorld {ref['instruction_words']}")
    print(f"  infeasible share:  ours {tasks['infeasible']:.1%}, OSWorld {ref['infeasible_share']:.1%}")
    print(f"  starts from a file: ours {tasks['starts']:.1%}, OSWorld {ref['starts_from_a_file_share']:.1%}")
    print(f"  several checkers:  ours {tasks['multi']:.1%}, OSWorld {ref['multi_checker_share']:.1%}")

    print("\nSummary (distance, property):")
    failed = False
    for d, name in sorted(worst, reverse=True):
        flag = "  <-- too far" if d > args.max_distance else ""
        failed |= d > args.max_distance
        print(f"  {d:.3f}  {name}{flag}")
    sys.exit(1 if failed else 0)


if __name__ == "__main__":
    main()
