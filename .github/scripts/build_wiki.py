"""Builds the GitHub wiki from `docs/config`.

Copies every page into a checkout of the wiki repository, replacing what is
there. `README.md` becomes the wiki's `Home` page, links between pages lose
their `.md`, links to other files in the repository point at them on GitHub,
and a sidebar and footer are generated. A link to a missing file fails the
build.

Usage: build_wiki.py <source dir> <wiki checkout> --repo <owner/name> --ref <branch>
"""

import argparse
import re
import shutil
import sys
from pathlib import Path

LINK = re.compile(r"\]\(([^)\s]+)\)")
INDEX = "README.md"


def page_name(path: Path) -> str:
    """Wiki page name of a source page: its file name without `.md`."""
    return "Home" if path.name == INDEX else path.stem


class Builder:
    def __init__(self, source: Path, repo: str, ref: str) -> None:
        self.source = source.resolve()
        self.root = Path.cwd().resolve()
        self.repo = repo
        self.ref = ref
        self.errors: list[str] = []

    def rewrite_link(self, page: Path, target: str) -> str:
        """Wiki form of a link found in `page`."""
        if re.match(r"^[a-z]+:", target) or target.startswith("#"):
            return target

        path, _, anchor = target.partition("#")
        anchor = f"#{anchor}" if anchor else ""
        resolved = (page.parent / path).resolve()

        if not resolved.exists():
            self.errors.append(f"{page.name}: no such file: {target}")
            return target

        if resolved.parent == self.source and resolved.suffix == ".md":
            return page_name(resolved) + anchor

        kind = "blob" if resolved.is_file() else "tree"
        relative = resolved.relative_to(self.root).as_posix()
        return f"https://github.com/{self.repo}/{kind}/{self.ref}/{relative}{anchor}"

    def convert(self, page: Path) -> str:
        """The page's text with its links rewritten, code blocks left alone."""
        lines = []
        in_code = False
        for line in page.read_text(encoding="utf-8").splitlines():
            if line.lstrip().startswith("```"):
                in_code = not in_code
            elif not in_code:
                line = LINK.sub(
                    lambda m: f"]({self.rewrite_link(page, m.group(1))})", line
                )
            lines.append(line)
        return "\n".join(lines) + "\n"

    def sidebar(self) -> str:
        """Every page and guide the index links to, in its order."""
        index = self.source / INDEX
        pages = ["- [Home](Home)"]
        guides = []
        seen = set()

        text = index.read_text(encoding="utf-8")
        for title, target in re.findall(r"\[([^\]]+)\]\(([^)\s#]+)", text):
            if target in seen or re.match(r"^[a-z]+:", target):
                continue
            seen.add(target)
            resolved = (index.parent / target).resolve()
            if resolved.suffix != ".md":
                continue
            entry = f"- [{title}]({self.rewrite_link(index, target)})"
            if resolved.parent == self.source:
                pages.append(entry)
            else:
                guides.append(entry)

        sidebar = "**Config**\n\n" + "\n".join(pages) + "\n"
        if guides:
            sidebar += "\n**Guides**\n\n" + "\n".join(guides) + "\n"
        return sidebar

    def footer(self) -> str:
        url = f"https://github.com/{self.repo}/tree/{self.ref}/{self.source.relative_to(self.root).as_posix()}"
        return f"Generated from [`docs/config`]({url}). Edit the pages there; changes here are overwritten.\n"


def main() -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument("source", type=Path)
    parser.add_argument("wiki", type=Path)
    parser.add_argument("--repo", required=True)
    parser.add_argument("--ref", required=True)
    args = parser.parse_args()

    builder = Builder(args.source, args.repo, args.ref)
    pages = {
        f"{page_name(page)}.md": builder.convert(page)
        for page in sorted(builder.source.glob("*.md"))
    }
    pages["_Sidebar.md"] = builder.sidebar()
    pages["_Footer.md"] = builder.footer()

    if builder.errors:
        print("\n".join(builder.errors), file=sys.stderr)
        return 1

    args.wiki.mkdir(parents=True, exist_ok=True)
    for entry in args.wiki.iterdir():
        if entry.name == ".git":
            continue
        if entry.is_dir():
            shutil.rmtree(entry)
        else:
            entry.unlink()

    for name, text in pages.items():
        (args.wiki / name).write_text(text, encoding="utf-8")

    print(f"Wrote {len(pages)} pages to {args.wiki}.")
    return 0


if __name__ == "__main__":
    sys.exit(main())
