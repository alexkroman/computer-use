#!/usr/bin/python3.12
"""Captures real application windows with the position of every control.

The generated scenes (generate.cjs) are tidy mock-ups; the public grounding
sets are screenshots of real programs, with their crowded toolbars of
unlabelled icons. This script takes the same kind of screenshot here: it
starts an application in its own virtual display, optionally opens a menu
or dialog, and saves the screenshot next to a dump of the accessibility
tree, which says where each button, menu item and field is and what it is
called. `build_real.py` turns those into click targets.

    python3.12 evals/grounding/capture_real.py [--only calc] [--user cuabench]

Needs Xvfb, openbox, xdotool, wmctrl, ImageMagick, at-spi2-core,
python3-pyatspi and the applications themselves (scripts/setup-linux.sh).
Run as root it drops to `--user` for everything it starts.
"""

import argparse
import json
import os
import shutil
import subprocess
import sys
import time
from pathlib import Path

HERE = Path(__file__).resolve().parent
ROOT = HERE.parent.parent
FIXTURES = ROOT / "tasks" / "fixtures"


# One entry per screenshot: the program, what to open, the keys that bring
# up the menu or dialog to capture, and the screen it is taken on.
def K(*keys):
    return [["key", k] for k in keys]


SCENES = [
    # LibreOffice Calc
    ("calc-main", "soffice --norestore --calc sales.ods", [], "1920x1080"),
    ("calc-main-720", "soffice --norestore --calc inventory.ods", [], "1280x720"),
    ("calc-format-cells", "soffice --norestore --calc sales.ods", K("ctrl+1"), "1920x1080"),
    ("calc-find-replace", "soffice --norestore --calc people.ods", K("ctrl+h"), "1920x1080"),
    ("calc-menu-data", "soffice --norestore --calc sales.ods", K("alt+d"), "1920x1080"),
    ("calc-menu-format", "soffice --norestore --calc catalog.ods", K("alt+o"), "1280x720"),
    ("calc-menu-sheet", "soffice --norestore --calc sales.ods", K("alt+s"), "1920x1080"),
    ("calc-function-wizard", "soffice --norestore --calc inventory.ods", K("ctrl+F2"), "1920x1080"),
    ("calc-sidebar", "soffice --norestore --calc orders_dup.ods", K("ctrl+F5"), "1920x1080"),
    ("calc-options", "soffice --norestore --calc sales.ods", K("alt+F12"), "1920x1080"),
    ("calc-print", "soffice --norestore --calc people.ods", K("ctrl+p"), "1920x1080"),
    ("calc-paste-special", "soffice --norestore --calc sales.ods", K("ctrl+c", "ctrl+shift+v"), "1280x720"),
    # LibreOffice Writer
    ("writer-main", "soffice --norestore --writer letter.odt", [], "1920x1080"),
    ("writer-main-720", "soffice --norestore --writer review.odt", [], "1280x720"),
    ("writer-find-replace", "soffice --norestore --writer review.odt", K("ctrl+h"), "1920x1080"),
    ("writer-menu-insert", "soffice --norestore --writer letter.odt", K("alt+i"), "1920x1080"),
    ("writer-menu-format", "soffice --norestore --writer letter.odt", K("alt+o"), "1920x1080"),
    ("writer-menu-table", "soffice --norestore --writer review.odt", K("alt+a"), "1280x720"),
    ("writer-styles-sidebar", "soffice --norestore --writer letter.odt", K("F11"), "1920x1080"),
    ("writer-page-style", "soffice --norestore --writer letter.odt", K("alt+shift+p"), "1920x1080"),
    ("writer-print", "soffice --norestore --writer review.odt", K("ctrl+p"), "1920x1080"),
    ("writer-navigator", "soffice --norestore --writer review.odt", K("F5"), "1920x1080"),
    ("writer-insert-table", "soffice --norestore --writer letter.odt", K("ctrl+F12"), "1280x720"),
    ("writer-options", "soffice --norestore --writer letter.odt", K("alt+F12"), "1920x1080"),
    # LibreOffice Impress and Draw
    ("impress-start", "soffice --norestore --impress", [], "1920x1080"),
    ("impress-main", "soffice --norestore --impress", K("Escape"), "1920x1080"),
    ("impress-main-720", "soffice --norestore --impress", K("Escape"), "1280x720"),
    ("impress-menu-slide", "soffice --norestore --impress", K("Escape", "alt+s"), "1920x1080"),
    ("impress-menu-format", "soffice --norestore --impress", K("Escape", "alt+o"), "1920x1080"),
    ("impress-menu-view", "soffice --norestore --impress", K("Escape", "alt+v"), "1280x720"),
    ("draw-main", "soffice --norestore --draw", [], "1920x1080"),
    ("draw-menu-shape", "soffice --norestore --draw", K("alt+h"), "1920x1080"),
    # GIMP
    ("gimp-main", "gimp --no-splash", [], "1920x1080"),
    ("gimp-new-image", "gimp --no-splash", K("ctrl+n"), "1920x1080"),
    ("gimp-menu-filters", "gimp --no-splash", K("alt+r"), "1920x1080"),
    ("gimp-menu-colors", "gimp --no-splash", K("alt+c"), "1280x720"),
    # File manager, text editor, calculator
    ("files-main", "pcmanfm .", [], "1920x1080"),
    ("files-main-720", "pcmanfm .", [], "1280x720"),
    ("files-menu-view", "pcmanfm .", K("alt+v"), "1920x1080"),
    ("files-preferences", "pcmanfm .", K("alt+e", "Up", "Return"), "1920x1080"),
    ("editor-main", "mousepad notes.txt", [], "1280x720"),
    ("editor-replace", "mousepad notes.txt", K("ctrl+r"), "1920x1080"),
    ("editor-menu-document", "mousepad notes.txt", K("alt+d"), "1920x1080"),
    ("calculator-main", "galculator", [], "1280x720"),
]

INTERACTIVE = {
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
    "text",
    "entry",
    "list item",
    "slider",
    "tree item",
    "password text",
    "push button menu",
    "tool bar",
}
# Content, not controls: a spreadsheet's cells would be millions of nodes.
OPAQUE = {"table", "document spreadsheet", "document text", "document presentation", "document frame", "tree table", "canvas"}


def dump_tree(width, height):
    import pyatspi

    nodes = []

    def visit(node, chain, depth):
        try:
            role = node.getRoleName()
            states = node.getState()
            showing = states.contains(pyatspi.STATE_SHOWING) and states.contains(pyatspi.STATE_VISIBLE)
        except Exception:
            return
        if depth > 1 and not showing:
            return
        here = chain + [role]
        try:
            box = node.queryComponent().getExtents(pyatspi.DESKTOP_COORDS)
            x, y, w, h = box.x, box.y, box.width, box.height
        except Exception:
            x = y = w = h = 0
        if role in INTERACTIVE or role in ("dialog", "frame", "popup menu", "window", "alert", "label"):
            on_screen = w >= 4 and h >= 4 and x >= 0 and y >= 0 and x + w <= width and y + h <= height
            if on_screen or role in ("dialog", "frame"):
                try:
                    description = node.description or ""
                    active = states.contains(pyatspi.STATE_ACTIVE)
                    modal = states.contains(pyatspi.STATE_MODAL)
                    checked = states.contains(pyatspi.STATE_CHECKED)
                    enabled = states.contains(pyatspi.STATE_SENSITIVE) or states.contains(pyatspi.STATE_ENABLED)
                except Exception:
                    description, active, modal, checked, enabled = "", False, False, False, True
                nodes.append(
                    {
                        "role": role,
                        "name": node.name or "",
                        "description": description,
                        "box": [x, y, x + w, y + h],
                        "chain": here[-8:],
                        "active": active,
                        "modal": modal,
                        "checked": checked,
                        "enabled": enabled,
                    }
                )
        if role in OPAQUE or depth > 22:
            return
        try:
            count = min(node.childCount, 250)
        except Exception:
            return
        for i in range(count):
            try:
                child = node.getChildAtIndex(i)
            except Exception:
                continue
            if child is not None:
                visit(child, here, depth + 1)

    desktop = pyatspi.Registry.getDesktop(0)
    for app in desktop:
        if app is not None:
            visit(app, [], 0)
    return nodes


def sh(command, **kwargs):
    return subprocess.run(command, shell=True, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL, text=True, **kwargs).stdout


def inner(args):
    """Runs inside the session bus, as the sandbox user: one scene."""
    name, command, steps, size = json.loads(args.inner)
    width, height = (int(v) for v in size.split("x"))
    out = Path(args.out)
    home = out / "home" / name
    shutil.rmtree(home, ignore_errors=True)
    (home / "Documents").mkdir(parents=True)
    for fixture in FIXTURES.glob("*.od?"):
        shutil.copy(fixture, home / fixture.name)
    (home / "notes.txt").write_text(
        "Offsite checklist\n\n- book the venue\n- confirm catering for 24\n- send the agenda by Friday\n- arrange airport transfers\n"
    )
    for extra in ("Budget.pdf", "Team photo.jpg", "Archive.zip", "todo.md", "Invoice 1042.pdf"):
        (home / extra).write_text("placeholder\n")
    office = home / ".config/libreoffice/4/user"
    office.mkdir(parents=True)
    office.joinpath("registrymodifications.xcu").write_text(
        '<?xml version="1.0" encoding="UTF-8"?>\n<oor:items xmlns:oor="http://openoffice.org/2001/registry" '
        'xmlns:xs="http://www.w3.org/2001/XMLSchema" xmlns:xsi="http://www.w3.org/2001/XMLSchema-instance">\n'
        '<item oor:path="/org.openoffice.Office.Common/Misc"><prop oor:name="ShowTipOfTheDay" oor:op="fuse"><value>false</value></prop></item>\n'
        '<item oor:path="/org.openoffice.Setup/Office"><prop oor:name="ooSetupInstCompleted" oor:op="fuse"><value>true</value></prop></item>\n'
        "</oor:items>\n"
    )
    display = f":{args.display}"
    env = dict(
        os.environ,
        DISPLAY=display,
        HOME=str(home),
        GTK_MODULES="gail:atk-bridge",
        SAL_ACCESSIBILITY_ENABLED="1",
        SAL_USE_VCLPLUGIN="gtk3",
        CUA_SANDBOX="grounding-capture",
        QT_ACCESSIBILITY="1",
        NO_AT_BRIDGE="0",
        XDG_CONFIG_HOME=str(home / ".config"),
        XDG_CACHE_HOME=str(home / ".cache"),
        XDG_DATA_HOME=str(home / ".local/share"),
    )
    os.environ.update(env)
    os.chdir(home)
    started = []

    def start(command_line):
        started.append(
            subprocess.Popen(command_line, shell=True, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, start_new_session=True)
        )

    start(f"exec Xvfb {display} -screen 0 {size}x24 -nolisten tcp -ac")
    deadline = time.time() + 10
    while not Path(f"/tmp/.X11-unix/X{args.display}").exists() and time.time() < deadline:
        time.sleep(0.1)
    try:
        start("exec /usr/libexec/at-spi-bus-launcher --launch-immediately")
        sh("xsetroot -solid '#31506b'")
        start("exec openbox")
        time.sleep(0.5)
        start(f"exec {command}")
        deadline = time.time() + 60
        while time.time() < deadline and len(sh("wmctrl -l").strip().splitlines()) < 1:
            time.sleep(0.5)
        time.sleep(5 if "gimp" not in command else 12)
        # Most captures are of a maximized window, as on a working desktop.
        if not name.endswith("-windowed"):
            sh("wmctrl -r :ACTIVE: -b add,maximized_vert,maximized_horz")
            time.sleep(1.2)
        for kind, value in steps:
            if kind == "key":
                sh(f"xdotool key {value}")
                time.sleep(1.8)
        time.sleep(1.0)
        sh("xdotool mousemove 5 5")
        nodes = dump_tree(width, height)
        shot = out / f"{name}.png"
        sh(f"import -window root {shot}")
        (out / f"{name}.json").write_text(json.dumps({"name": name, "size": [width, height], "command": command, "nodes": nodes}))
        print(f"{name}: {len(nodes)} controls", flush=True)
    finally:
        sh("pkill -f 'CUA_SANDBOX=grounding-capture' ; true")
        for process in reversed(started):
            try:
                os.killpg(process.pid, 9)
            except Exception:
                pass
        sh("pkill -u $(id -u) -f soffice.bin; pkill -u $(id -u) -f oosplash; pkill -u $(id -u) gimp; true")


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--out", default=str(HERE / "data" / "real-raw"))
    parser.add_argument("--only", help="only scenes whose name contains this")
    parser.add_argument("--user", default="cuabench")
    parser.add_argument("--display", type=int, default=140)
    parser.add_argument("--inner")
    args = parser.parse_args()
    if args.inner:
        return inner(args)

    out = Path(args.out)
    out.mkdir(parents=True, exist_ok=True)
    prefix = []
    if os.geteuid() == 0:
        subprocess.run(["chown", "-R", f"{args.user}:{args.user}", str(out)], check=False)
        prefix = ["setpriv", f"--reuid={args.user}", f"--regid={args.user}", "--clear-groups"]
    for scene in SCENES:
        if args.only and args.only not in scene[0]:
            continue
        command = prefix + [
            "env",
            "-u",
            "XDG_DATA_DIRS",
            "dbus-run-session",
            "--",
            sys.executable,
            __file__,
            "--out",
            str(out),
            "--display",
            str(args.display),
            "--inner",
            json.dumps(scene),
        ]
        try:
            subprocess.run(command, timeout=150, stderr=subprocess.DEVNULL)
        except subprocess.TimeoutExpired:
            print(f"{scene[0]}: timed out", flush=True)
        subprocess.run(prefix + ["pkill", "-9", "-f", f"Xvfb :{args.display}"], check=False)
        for leftover in (f"/tmp/.X{args.display}-lock", f"/tmp/.X11-unix/X{args.display}"):
            subprocess.run(prefix + ["unlink", leftover], check=False, stderr=subprocess.DEVNULL)


if __name__ == "__main__":
    main()
