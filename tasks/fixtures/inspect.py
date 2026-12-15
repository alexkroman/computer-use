#!/usr/bin/env python3
"""State getters for evaluators: read facts out of OpenDocument files and
Chromium's Preferences. Each prints one short line; a missing file or
property prints nothing, so the metric simply fails."""

import json
import os
import sys
import xml.etree.ElementTree as ET
import zipfile

NS = {
    "office": "urn:oasis:names:tc:opendocument:xmlns:office:1.0",
    "style": "urn:oasis:names:tc:opendocument:xmlns:style:1.0",
    "text": "urn:oasis:names:tc:opendocument:xmlns:text:1.0",
    "table": "urn:oasis:names:tc:opendocument:xmlns:table:1.0",
    "fo": "urn:oasis:names:tc:opendocument:xmlns:xsl-fo-compatible:1.0",
    "draw": "urn:oasis:names:tc:opendocument:xmlns:drawing:1.0",
    "config": "urn:oasis:names:tc:opendocument:xmlns:config:1.0",
    "presentation": "urn:oasis:names:tc:opendocument:xmlns:presentation:1.0",
}


def q(name):
    prefix, local = name.split(":")
    return "{%s}%s" % (NS[prefix], local)


def part(path, name):
    with zipfile.ZipFile(os.path.expanduser(path)) as z:
        return ET.fromstring(z.read(name))


def styles_of(path):
    """style name -> {property: value}, following parent styles."""
    raw = {}
    for name in ("styles.xml", "content.xml"):
        for style in part(path, name).iter(q("style:style")):
            props = {}
            for child in style:
                for key, value in child.attrib.items():
                    props[key.split("}")[1]] = value
            raw[style.get(q("style:name"))] = (style.get(q("style:parent-style-name")), props)

    def resolve(name, seen=()):
        if name not in raw or name in seen:
            return {}
        parent, props = raw[name]
        merged = dict(resolve(parent, seen + (name,)))
        merged.update(props)
        return merged

    return {name: resolve(name) for name in raw}


def text_of(node):
    return "".join(node.itertext())


def paragraphs(path):
    body = part(path, "content.xml")
    return [p for p in body.iter() if p.tag in (q("text:p"), q("text:h"))]


def text_prop(path, needle, prop):
    """The property on the innermost styled run that contains `needle`."""
    styles = styles_of(path)
    for p in paragraphs(path):
        if needle not in text_of(p):
            continue
        for span in p.iter(q("text:span")):
            if needle in text_of(span):
                value = styles.get(span.get(q("text:style-name")), {}).get(prop)
                if value:
                    return value
        return styles.get(p.get(q("text:style-name")), {}).get(prop, "")
    return ""


def slides(path):
    """One dict per slide: title, body text (notes left out), notes text, image count."""
    out = []
    for page in part(path, "content.xml").iter(q("draw:page")):
        title, body, notes, images = "", [], "", 0
        for child in page:
            if child.tag == q("presentation:notes"):
                notes = " ".join(text_of(p) for p in child.iter(q("text:p"))).strip()
                continue
            images += sum(1 for _ in child.iter(q("draw:image")))
            words = [text_of(p) for p in child.iter(q("text:p")) if text_of(p).strip()]
            if child.get(q("presentation:class")) == "title":
                title = " ".join(words)
            else:
                body += words
        out.append({"title": title.strip(), "body": body, "notes": notes, "images": images})
    return out


def jsonc(path):
    """Settings files may carry // comments and trailing commas."""
    import re

    text = open(os.path.expanduser(path)).read()
    text = re.sub(r'("(?:[^"\\\\]|\\\\.)*")|//[^\n]*|/\*.*?\*/', lambda m: m.group(1) or "", text, flags=re.DOTALL)
    return json.loads(re.sub(r",(\s*[}\]])", r"\1", text))


def rows(path, sheet=0):
    table = list(part(path, "content.xml").iter(q("table:table")))[sheet]
    return table, [r for r in table.iter(q("table:table-row"))]


def main():
    cmd, args = sys.argv[1], sys.argv[2:]
    if cmd == "sheets":
        print(",".join(t.get(q("table:name")) for t in part(args[0], "content.xml").iter(q("table:table"))))
    elif cmd == "text-prop":  # FILE NEEDLE PROPERTY, e.g. font-weight, font-size, text-align
        print(text_prop(args[0], args[1], args[2]))
    elif cmd == "row-bold":  # FILE ROW(1-based): yes when every filled cell in the row is bold
        styles = styles_of(args[0])
        _, all_rows = rows(args[0])
        row = all_rows[int(args[1]) - 1]
        cells = [c for c in row.iter(q("table:table-cell")) if text_of(c).strip()]
        default = row.get(q("table:default-cell-style-name"))
        bold = [styles.get(c.get(q("table:style-name")) or default, {}).get("font-weight") == "bold" for c in cells]
        print("yes" if cells and all(bold) else "no")
    elif cmd == "frozen-rows":  # FILE: number of rows frozen at the top of the first sheet
        root = part(args[0], "settings.xml")
        items = {i.get(q("config:name")): (i.text or "") for i in root.iter(q("config:config-item"))}
        print(items.get("VerticalSplitPosition", "0") if items.get("VerticalSplitMode") == "2" else "0")
    elif cmd == "orientation":
        for node in part(args[0], "styles.xml").iter(q("style:page-layout-properties")):
            print(node.get(q("style:print-orientation"), "portrait"))
            break
    elif cmd == "has-chart":
        with zipfile.ZipFile(os.path.expanduser(args[0])) as z:
            charts = [n for n in z.namelist() if n.startswith("Object") and n.endswith("content.xml")]
        print("yes" if charts else "no")
    elif cmd == "text-table":  # FILE: COLUMNSxROWS of the first table in a text document
        for table in part(args[0], "content.xml").iter(q("table:table")):
            columns = 0
            for col in table.findall(q("table:table-column")):
                columns += int(col.get(q("table:number-columns-repeated"), "1"))
            print("%dx%d" % (columns, len(list(table.iter(q("table:table-row"))))))
            break
    elif cmd == "heading-level":  # FILE NEEDLE: outline level of the heading containing NEEDLE
        for h in part(args[0], "content.xml").iter(q("text:h")):
            if args[1] in text_of(h):
                print(h.get(q("text:outline-level"), "1"))
                break
    elif cmd == "header-text":  # FILE: text of the page header
        for h in part(args[0], "styles.xml").iter(q("style:header")):
            print(text_of(h).strip())
            break
    elif cmd == "footer-page-number":
        found = any(f.find(".//" + q("text:page-number")) is not None for f in part(args[0], "styles.xml").iter(q("style:footer")))
        print("yes" if found else "no")
    elif cmd == "csv-norm":  # FILE: rows joined by "|", numbers normalized ("$289.00" -> 289)
        import csv

        out = []
        for row in csv.reader(open(os.path.expanduser(args[0]))):
            cells = []
            for cell in row:
                raw = cell.strip().replace("$", "").replace(",", "")
                try:
                    cells.append("%g" % float(raw))
                except ValueError:
                    cells.append(cell.strip())
            while cells and cells[-1] == "":
                cells.pop()
            if cells:
                out.append(",".join(cells))
        print("|".join(out))
    elif cmd == "slide-titles":  # FILE: every slide's title, joined by "|"
        print("|".join(s["title"] for s in slides(args[0])))
    elif cmd == "slide":  # FILE N FIELD(title|body|notes|images), N is 1-based
        value = slides(args[0])[int(args[1]) - 1][args[2]]
        print("|".join(value) if isinstance(value, list) else value)
    elif cmd == "json-get":  # FILE KEY: one top-level key of a JSON settings file
        value = jsonc(args[0]).get(args[1], "")
        print(value if isinstance(value, str) else json.dumps(value))
    elif cmd == "ini-get":  # FILE KEY: last uncommented KEY=VALUE line
        value = ""
        for line in open(os.path.expanduser(args[0])):
            if line.strip().startswith(args[1] + "="):
                value = line.strip().split("=", 1)[1]
        print(value)
    elif cmd == "image-size":  # FILE: WIDTHxHEIGHT, read by ImageMagick; XCF read from its header
        import struct
        import subprocess

        path = os.path.expanduser(args[0])
        if path.endswith(".xcf"):
            head = open(path, "rb").read(22)
            print("%dx%d" % struct.unpack(">II", head[14:22]) if head.startswith(b"gimp xcf") else "")
        else:
            print(subprocess.run(["identify", "-format", "%wx%h", path + "[0]"], capture_output=True, text=True).stdout)
    elif cmd == "pixel":  # FILE XFRACTION YFRACTION: red, blue, white, gray or other
        import subprocess

        fx = "%%[fx:int(255*p{w*%s,h*%s}.r)] %%[fx:int(255*p{w*%s,h*%s}.g)] %%[fx:int(255*p{w*%s,h*%s}.b)]" % ((args[1], args[2]) * 3)
        out = subprocess.run(
            ["convert", os.path.expanduser(args[0]) + "[0]", "-format", fx, "info:"], capture_output=True, text=True
        ).stdout
        r, g, b = (int(v) for v in out.split())
        spread = max(r, g, b) - min(r, g, b)
        print("white" if min(r, g, b) > 230 else "gray" if spread < 12 else "red" if r > b + 60 else "blue" if b > r + 60 else "other")
    elif cmd == "image-count":  # FILE: pictures embedded in a text document
        print(sum(1 for _ in part(args[0], "content.xml").iter(q("draw:image"))))
    elif cmd == "sheet":  # FILE NAME: a sheet's filled cells, rows joined by "|", numbers by value
        for table in part(args[0], "content.xml").iter(q("table:table")):
            if table.get(q("table:name")) != args[1]:
                continue
            out = []
            for row in table.iter(q("table:table-row")):
                cells = []
                for cell in row:
                    if cell.tag not in (q("table:table-cell"), q("table:covered-table-cell")):
                        continue
                    value = cell.get(q("office:value"))
                    shown = ("%g" % float(value)) if value is not None else " ".join(text_of(p) for p in cell.iter(q("text:p"))).strip()
                    cells += [shown] * min(int(cell.get(q("table:number-columns-repeated"), "1")), 50)
                while cells and cells[-1] == "":
                    cells.pop()
                if cells:
                    out.append(",".join(cells))
            print("|".join(out))
    elif cmd == "table-cells":  # FILE: the first text-document table, rows joined by "|"
        for table in part(args[0], "content.xml").iter(q("table:table")):
            out = []
            for row in table.iter(q("table:table-row")):
                out.append(",".join(text_of(c).strip() for c in row.iter(q("table:table-cell"))))
            print("|".join(out))
            break
    elif cmd == "keybinding":  # FILE KEY: the command bound to KEY in a VS Code keybindings file
        for entry in jsonc(args[0]):
            if entry.get("key", "").lower().replace(" ", "") == args[1]:
                print(entry.get("command", ""))
    elif cmd == "submissions":  # every form submission, sorted, as key=value lists
        lines = []
        for line in open(os.path.expanduser("~/submissions.jsonl")):
            record = json.loads(line)
            lines.append(";".join("%s=%s" % (k, record[k]) for k in sorted(record) if k != "_form"))
        print("|".join(sorted(lines)))
    elif cmd == "chrome-pref":  # DOTTED.KEY in the browser profile's Preferences
        prefs = json.load(open(os.path.expanduser("~/.chrome-profile/Default/Preferences")))
        for key in args[0].split("."):
            prefs = prefs.get(key, {}) if isinstance(prefs, dict) else {}
        print(json.dumps(prefs) if prefs != {} else "")
    else:
        sys.exit("unknown command " + cmd)


if __name__ == "__main__":
    try:
        main()
    except (OSError, KeyError, IndexError, ValueError, zipfile.BadZipFile, ET.ParseError):
        pass
