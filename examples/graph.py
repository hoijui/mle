# SPDX-FileCopyrightText: 2026 cliecy
# SPDX-License-Identifier: AGPL-3.0-or-later

"""Convert mle --anchors --result-format json on stdin to Graphviz DOT."""

import json
import posixpath as path
import re
import sys

data = json.load(sys.stdin)
nodes = {}
edges = set()


def node(file, fragment=None):
    key = (file, fragment)
    if key not in nodes:
        number = len(nodes)
        nodes[key] = number
        label = file if fragment is None else f"{file}#{fragment}"
        shape = "box" if fragment is None else "ellipse"
        print(f"  {number} [shape={shape}, label={json.dumps(label, ensure_ascii=False)}]")
    return nodes[key]


print("digraph links {")
print('  rankdir=LR; node [fontname="Helvetica", style=filled, fillcolor="#eef6ff"]')
for anchor in data.get("anchors", []):
    file = path.normpath(anchor["src_file"])
    edges.add((node(file), node(file, anchor["name"]), "dashed"))

for link in data.get("links", []):
    source = path.normpath(link["src_file"])
    target = link["trg_link"]
    if not target:
        target = source
    elif not re.match(r"[a-zA-Z][a-zA-Z0-9+.-]*:|//", target):
        target = path.normpath(path.join(path.dirname(source), target))
    edges.add((node(source), node(target, link["trg_fragment"] or None), "solid"))

for start, end, style in sorted(edges):
    color = "#778899" if style == "dashed" else "#185b91"
    print(f'  {start} -> {end} [style={style}, color="{color}"]')
print("}")
