#!/usr/bin/env python3
"""Switch every install instruction in the repo between crates.io and GitHub.

    python3 scripts/install-source.py github      # before the first release: install from GitHub
    python3 scripts/install-source.py crates.io   # once the crates are published
    python3 scripts/install-source.py --check crates.io   # fail if anything still says otherwise

It rewrites the README, docs, agent files, the website's home page, the page generator's flag and
the gallery's flag. Afterwards rebuild the website, because Vercel serves website/ as committed:

    ./scripts/build-web.sh && python3 scripts/gen-site.py
"""
import re
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
REPO = "https://github.com/ahmedzulfi/glowkit"
GIT = f"--git {REPO}"

DOCS = [
    "README.md",
    "agents/AGENTS.md",
    "agents/CLAUDE.md",
    "agents/mcp/README.md",
    "agents/mcp/claude-code.sh",
    "agents/skills/glowkit/SKILL.md",
    "agents/starter/Cargo.toml",
    "crates/glowkit-cli/README.md",
    "crates/glowkit-mcp/README.md",
    "crates/glowkit-stream/README.md",
    "crates/glowkit/docs/CUSTOMIZING.md",
    *sorted(str(p.relative_to(ROOT)) for p in (ROOT / "docs/recipes").glob("*.md")),
    "website/index.html",
]

# (what crates.io mode says, what GitHub mode says), as regular expressions with their replacements
RULES = [
    (r'(glowkit(?:-stream)?) = "0\.1"', r'\1 = "0.1"',
     rf'(glowkit(?:-stream)?) = \{{ git = "{REPO}" \}}', rf'\1 = {{ git = "{REPO}" }}'),
    (r'(glowkit(?:-stream)? = |or: )\{ version = "0\.1",', r'\1{ version = "0.1",',
     rf'(glowkit(?:-stream)? = |or: )\{{ git = "{REPO}",', rf'\1{{ git = "{REPO}",'),
    (r"cargo install (glowkit-\w+)\b(?! --git)", r"cargo install \1",
     rf"cargo install (glowkit-\w+) {GIT}", rf"cargo install \1 {GIT}"),
    # the README's crate table: libraries link to docs.rs and the two tools to crates.io, or all to their folders
    (r"\[`(glowkit(?:-(?!mcp|cli)\w+)?)`\]\(https://docs\.rs/\1\) \|", r"[`\1`](https://docs.rs/\1) |",
     r"\[`(glowkit(?:-(?!mcp|cli)\w+)?)`\]\(crates/\1\) \|", r"[`\1`](crates/\1) |"),
    (r"\[`(glowkit-(?:mcp|cli))`\]\(https://crates\.io/crates/\1\) \|", r"[`\1`](https://crates.io/crates/\1) |",
     r"\[`(glowkit-(?:mcp|cli))`\]\(crates/\1\) \|", r"[`\1`](crates/\1) |"),
]

# exact passages: path, crates.io text, GitHub text
PASSAGES = [
    ("README.md",
     """[![crates.io](https://img.shields.io/crates/v/glowkit.svg)](https://crates.io/crates/glowkit)
[![docs.rs](https://img.shields.io/docsrs/glowkit)](https://docs.rs/glowkit)
[![CI]""", "[![CI]"),
    ("README.md", "```bash\ncargo add glowkit eframe@0.37\n```\n",
     f"""```bash
cargo add eframe@0.37
cargo add glowkit {GIT}
```

The crates.io release is on its way. Until then, install it from GitHub as above.
"""),
    ("README.md", "CUSTOMIZING.md) and [API docs](https://docs.rs/glowkit)\n* [Ports]", "CUSTOMIZING.md)\n* [Ports]"),
    ("crates/glowkit-cli/README.md", "[`glowkit`](https://crates.io/crates/glowkit)", f"[`glowkit`]({REPO})"),
    ("agents/mcp/README.md", "# from crates.io", "# from GitHub"),
    ("website/index.html", "$ cargo add glowkit</button>", "Copy install command</button>"),
    ("website/index.html", 'writeText("cargo add glowkit")', f'writeText("cargo add glowkit {GIT}")'),
    ("website/index.html", '(b.textContent = "$ cargo add glowkit")', '(b.textContent = "Copy install command")'),
    ("scripts/gen-site.py", "\nON_CRATES_IO = True\n", "\nON_CRATES_IO = False\n"),
    ("apps/gallery/src/ui.rs", "const ON_CRATES_IO: bool = true;", "const ON_CRATES_IO: bool = false;"),
]


def switch(target):
    """The files that change when switching to `target`, with their new text."""
    changed = {}
    for rel in dict.fromkeys(DOCS + [p[0] for p in PASSAGES]):
        old = text = (ROOT / rel).read_text(encoding="utf-8")
        for path, crates, github in PASSAGES:
            have, want = (github, crates) if target == "crates.io" else (crates, github)
            if path != rel or (want in text and not (have in text and have not in want)):
                continue
            if have not in text:
                sys.exit(f"{rel}: found neither version of this passage, fix it by hand:\n{have}")
            text = text.replace(have, want, 1)
        if rel in DOCS:
            for crates_re, crates_to, github_re, github_to in RULES:
                text = re.sub(github_re, crates_to, text) if target == "crates.io" else re.sub(crates_re, github_to, text)
        if text != old:
            changed[rel] = text
    return changed


def main():
    args = [a for a in sys.argv[1:] if a != "--check"]
    if args not in (["github"], ["crates.io"]):
        sys.exit(__doc__)
    changed = switch(args[0])
    if "--check" in sys.argv:
        for rel in changed:
            print(f"{rel} does not install from {args[0]}")
        sys.exit(1 if changed else 0)
    for rel, text in changed.items():
        (ROOT / rel).write_text(text, encoding="utf-8")
        print(f"updated {rel}")


main()
