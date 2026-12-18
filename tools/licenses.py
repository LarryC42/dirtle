"""Writes docs/help/licenses.md and docs/help/license-texts.md from the crates Dirtle ships.

Run from the project root after changing dependencies:
    python tools/licenses.py
It reads `cargo metadata` and the license files in the local cargo registry.
"""
import glob, json, os, re, subprocess

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
meta = json.loads(subprocess.run(
    ["cargo", "metadata", "--format-version", "1", "--filter-platform", "x86_64-pc-windows-msvc"],
    cwd=ROOT, capture_output=True, text=True, encoding="utf-8", check=True).stdout)
pkgs = {p["id"]: p for p in meta["packages"]}
nodes = {n["id"]: n for n in meta["resolve"]["nodes"]}
root = meta["resolve"]["root"]

# Only what ends up in the program: normal dependencies, not build or test ones.
shipped, stack = {root}, [root]
while stack:
    for dep in nodes[stack.pop()]["deps"]:
        if any(k["kind"] is None for k in dep["dep_kinds"]) and dep["pkg"] not in shipped:
            shipped.add(dep["pkg"])
            stack.append(dep["pkg"])
shipped.discard(root)


def license_files(p):
    folder = os.path.dirname(p["manifest_path"])
    return sorted(f for f in glob.glob(folder + "/*")
                  if re.search(r"LICEN|COPYING|NOTICE", os.path.basename(f), re.I) and os.path.isfile(f))


def read(path):
    return open(path, encoding="utf-8", errors="replace").read().replace("\r\n", "\n")


def copyrights(p):
    found = []
    for f in license_files(p):
        if re.search(r"APACHE|GPL", os.path.basename(f), re.I):
            continue  # the Apache text's own boilerplate line is not a notice
        for line in read(f).splitlines():
            line = line.strip(" \t*#>")
            if re.match(r"(?i)copyright\s+(\(c\)|©|\d{4})", line) and line not in found and "[yyyy]" not in line:
                found.append(line.rstrip("."))
    if not found and p["authors"]:
        found.append("Copyright " + ", ".join(re.sub(r"\s*<[^>]*>", "", a) for a in p["authors"]))
    found = [re.sub(r"\s*<[^>]*>?", "", f) for f in found]
    return "; ".join(found[:3])


def cell(text):
    return text.replace("|", "/").replace("<", "&lt;")


rows = []
for pid in shipped:
    p = pkgs[pid]
    lic = (p["license"] or "").replace("/", " OR ")
    if p["name"].startswith("kit-"):
        lic = lic or "By the author of Dirtle"
    name = f'[{p["name"]}]({p["repository"]})' if p.get("repository") else p["name"]
    rows.append((p["name"].lower(), f'| {name} | {p["version"]} | {cell(lic or "See its repository")} | {cell(copyrights(p))} |'))
rows.sort()

out = f"""# Licenses

Dirtle is built with open-source software. This page lists every component that ships inside
`dirtle.exe`, with its license and copyright notice. The full license texts are on
[License texts](license-texts.md).

## Dirtle

Dirtle is © 2026 LarryC42.

## Artwork

- The Dirtle icon belongs to Dirtle.
- The turtle photographs in the About box were generated for Dirtle with an AI image model. They are not pictures of real animals.

## Fonts

Dirtle's text is drawn with the fonts that come with egui:

| Font | License |
|---|---|
| Ubuntu Light | Ubuntu Font Licence 1.0 |
| Hack | MIT |
| Noto Emoji | SIL Open Font License 1.1 |
| emoji-icon-font | MIT |

## Rust crates

{len(rows)} crates. Where a crate offers a choice of licenses, Dirtle uses it under the first permissive one listed.

| Crate | Version | License | Copyright |
|---|---|---|---|
""" + "\n".join(r for _, r in rows) + "\n"
open(os.path.join(ROOT, "docs", "help", "licenses.md"), "w", encoding="utf-8", newline="\n").write(out)


def text_from(crate, pattern):
    for p in pkgs.values():
        if p["name"] == crate:
            for f in license_files(p):
                if re.search(pattern, os.path.basename(f), re.I):
                    return read(f).strip("\n")
    raise SystemExit(f"no license text {pattern} in {crate}")


# One real copy of each license, taken from a crate that ships it.
texts = [
    ("MIT License", "serde", r"MIT", "Each MIT-licensed crate has its own copyright line, shown on the Licenses page. The text is otherwise the same:"),
    ("Apache License 2.0", "serde", r"APACHE", ""),
    ("Unicode License v3", "icu_provider", r"^LICENSE$", ""),
    ("zlib License", "foldhash", r"^LICENSE$", ""),
    ("Boost Software License 1.0", "error-code", r"^LICENSE$", ""),
    ("ISC License", "libloading", r"^LICENSE$", ""),
    ("BSD 3-Clause License", "pxfm", r"^LICENSE\.md$", ""),
]
doc = "# License texts\n\nThe full text of each license used by the components listed on [Licenses](licenses.md).\n"
for title, crate, pattern, note in texts:
    body = text_from(crate, pattern).replace("```", "'''")
    doc += f"\n## {title}\n\n" + (note + "\n\n" if note else "") + f"As shipped with `{crate}`.\n\n```text\n{body}\n```\n"
doc += """
## Other licenses

These are longer, so Dirtle links to them:

- Mozilla Public License 2.0 (the `option-ext` crate): [mozilla.org/MPL/2.0](https://www.mozilla.org/MPL/2.0/)
- SIL Open Font License 1.1 (Noto Emoji): [openfontlicense.org](https://openfontlicense.org)
- Ubuntu Font Licence 1.0 (Ubuntu Light): [ubuntu.com/legal/font-licence](https://ubuntu.com/legal/font-licence)
"""
open(os.path.join(ROOT, "docs", "help", "license-texts.md"), "w", encoding="utf-8", newline="\n").write(doc)
print(len(rows), "crates;", len(out), "+", len(doc), "bytes")
