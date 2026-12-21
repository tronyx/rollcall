"""MkDocs hooks for the Rollcall docs site (mkdocs.yml).

The pages in docs/ are written for GitHub, which also shows them as they
are, so the site adapts to them instead of the other way round:
- headings get GitHub's anchors ("## ➕ Adding a spool" is #-adding-a-spool),
  so every link that works on GitHub works on the site;
- a link out of docs/ ("../CHANGELOG.md") points at that file on GitHub;
- GitHub's alerts ("> [!NOTE]") become Material's admonitions;
- the "← All documentation" line under a page's title goes, since the site
  has its own navigation;
- the home page is the README (the repository's front page), for people who
  find the site first, with docs/README.md's list of pages in place of the
  README's shorter one.
Code blocks and inline code are left alone.
"""

import posixpath
import re
from pathlib import Path

REPO = "https://github.com/tronyx/rollcall/blob/develop/"

CODE = re.compile(r"^ *```.*?^ *```[^\n]*$|`[^`\n]*`", re.MULTILINE | re.DOTALL)
LINK = re.compile(r"(\]\(<?)([^)\s>]+)")
ALERT = re.compile(r"^> \[!(NOTE|TIP|IMPORTANT|WARNING|CAUTION)\][ \t]*\n((?:>.*\n?)*)", re.MULTILINE)
BACK = re.compile(r"^\[← [^\n]*\n\n?", re.MULTILINE)
KINDS = {"NOTE": "note", "TIP": "tip", "IMPORTANT": "info", "WARNING": "warning", "CAUTION": "danger"}


def github_slug(value, separator="-"):
    """A heading's anchor as GitHub makes it: lower case, letters, digits,
    spaces, hyphens, underscores and the emoji variation selector kept,
    spaces made hyphens. The toc extension then numbers repeats as GitHub
    does (-1, -2)."""
    kept = "".join(c for c in value.strip().lower() if c.isalnum() or c in " -_️")
    return kept.replace(" ", separator)


def on_config(config):
    config.mdx_configs.setdefault("toc", {})["slugify"] = github_slug
    return config


def _outside(target, page_dir):
    """A link that leaves docs/ goes to the file on GitHub."""
    if re.match(r"^[a-z][a-z+.-]*:", target):
        return target
    # GitHub's anchors keep the emoji variation selector, which the pages
    # spell %EF%B8%8F; written out, MkDocs can check the link.
    target = target.replace("%EF%B8%8F", "\ufe0f")
    if target.startswith("#"):
        return target
    path, hash_, anchor = target.partition("#")
    resolved = posixpath.normpath(posixpath.join("docs", page_dir, path))
    if resolved.startswith("docs/") or resolved == "docs":
        return target
    return REPO + resolved + hash_ + anchor


ROOT = Path(__file__).resolve().parents[2]
PICTURE = re.compile(r"<picture>.*?</picture>\n", re.DOTALL)
SECTION = re.compile(r"^## ", re.MULTILINE)
DOCS_SECTION = "## 📖 Documentation"


def _from_root(m):
    """A README link, written from the repository's root, as docs/ sees it."""
    target = m.group(2)
    if re.match(r"^[a-z][a-z+.-]*:", target) or target.startswith("#"):
        return m.group(0)
    if target.startswith("docs/"):
        return m.group(1) + target[len("docs/"):]
    return m.group(1) + "../" + target


def home_page(docs_index):
    """The site's home: the README, with the documentation section swapped
    for docs/README.md's full list of pages."""
    readme = (ROOT / "README.md").read_text(encoding="utf-8")
    # A small logo in the title in place of the README's emoji, and not the
    # large one under it. The title names the site, as the header does.
    readme = re.sub(r"^!\[Rollcall logo\]\(frontend/static/logo\.svg\)\n\n?", "", readme, count=1, flags=re.MULTILINE)
    # The site's footer already says how it's licensed.
    readme = re.sub(r"^\[!\[License[^\n]*\n", "", readme, count=1, flags=re.MULTILINE)
    readme = re.sub(
        r"^# \S+ Rollcall$",
        '# ![](docs/images/logo.svg){ width="48" style="vertical-align: middle; margin-right: 0.25em" } Rollcall Documentation',
        readme,
        count=1,
        flags=re.MULTILINE,
    )
    # Material shows #only-light and #only-dark pictures in that mode.
    readme = PICTURE.sub(
        "![The Rollcall dashboard](docs/images/dashboard.png#only-light)\n"
        "![The Rollcall dashboard](docs/images/dashboard-dark.png#only-dark)\n",
        readme,
    )
    readme = LINK.sub(_from_root, readme)

    start = readme.index(DOCS_SECTION)
    end = SECTION.search(readme, start + len(DOCS_SECTION)).start()
    # docs/README.md without its title and the line pointing at the README.
    pages = docs_index.split("\n", 1)[1].lstrip("\n")
    pages = pages.split("\n\n", 1)[1] if pages.startswith("The [README]") else pages
    # Its closing line on contributing is in the README's own sections below.
    pages = pages.rstrip().rsplit("\n\n", 1)[0] if "\n\nTo contribute" in pages else pages
    github = (
        "Rollcall's code, releases and issues are on "
        "[GitHub](https://github.com/tronyx/rollcall), where the "
        "[README](../README.md) has this same introduction.\n\n"
    )
    return readme[:start] + DOCS_SECTION + "\n\n" + github + pages.rstrip() + "\n\n" + readme[end:]


def _alert(m):
    body = re.sub(r"^> ?", "    ", m.group(2), flags=re.MULTILINE)
    return f"!!! {KINDS[m.group(1)]}\n\n{body}\n"


def on_page_markdown(markdown, page, config, files):
    page_dir = posixpath.dirname(page.file.src_uri)
    if page.file.src_uri == "README.md":
        markdown = home_page(markdown)
        page.edit_url = config.repo_url.rstrip("/") + "/edit/develop/README.md"
    markdown = BACK.sub("", markdown, count=1)

    def rewrite(segment):
        segment = ALERT.sub(_alert, segment)
        return LINK.sub(lambda m: m.group(1) + _outside(m.group(2), page_dir), segment)

    out, last = [], 0
    for code in CODE.finditer(markdown):
        out += [rewrite(markdown[last:code.start()]), code.group()]
        last = code.end()
    return "".join([*out, rewrite(markdown[last:])])
