"""Check the assembled Pages artifact and write the public checksum list."""
import hashlib
import re
import tarfile
import zipfile
from html.parser import HTMLParser
from pathlib import Path
from urllib.parse import urlsplit

SITE = Path(__file__).resolve().parents[1] / "site"
PACKAGES = {
    "mac": ("OpenCFO-mac-arm64.zip", "Open CFO.app/Contents/MacOS/OpenCFO", b"\xcf\xfa\xed\xfe"),
    "windows": ("OpenCFO-windows-x64.zip", "OpenCFO.exe", b"MZ"),
    "linux": ("OpenCFO-linux-x64.tar.gz", "open-cfo", b"\x7fELF"),
}


class Page(HTMLParser):
    def __init__(self):
        super().__init__()
        self.links = []
        self.ids = set()
        self.downloads = {}
        self.screens = []
        self.in_preview = False
        self.switches = []
        self.demo = None
        self.video = None

    def handle_starttag(self, tag, attrs):
        attrs = dict(attrs)
        if "id" in attrs:
            self.ids.add(attrs["id"])
        if tag == "a" and "download" in attrs:
            self.downloads[attrs["id"]] = attrs["href"]
        if tag == "div" and attrs.get("id") == "preview":
            self.in_preview = True
        if tag == "img" and self.in_preview:
            self.screens.append(attrs)
        if tag == "button" and attrs.get("aria-controls") == "preview":
            self.switches.append(attrs)
        if attrs.get("id") == "demo":
            self.demo = attrs["href"]
        if tag == "video":
            self.video = attrs["src"]
        self.links.extend(attrs[key] for key in ("href", "src", "poster") if key in attrs)

    def handle_endtag(self, tag):
        if tag == "div":
            self.in_preview = False


def check_archive(path, executable, magic):
    if path.suffix == ".zip":
        with zipfile.ZipFile(path) as archive:
            if archive.testzip() is not None:
                raise ValueError(f"Corrupt archive: {path}")
            data = archive.read(executable)
    else:
        with tarfile.open(path) as archive:
            if not archive.getmember(executable).mode & 0o111:
                raise ValueError(f"Not executable: {executable}")
            data = archive.extractfile(executable).read()
    if not data.startswith(magic):
        raise ValueError(f"Unexpected executable format in {path}")


page = Page()
page.feed((SITE / "index.html").read_text())
if not page.demo or page.demo != page.video:
    raise ValueError("Watch demo and the video player must use the same clip")
if not page.screens or len(page.screens) != len(page.switches):
    raise ValueError("Each tour screenshot needs a matching control")
for index, (screen, button) in enumerate(zip(page.screens, page.switches)):
    if not screen.get("alt") or (index and not button.get("data-caption")):
        raise ValueError(f"Missing tour description for {screen['src']}")
    if ("hidden" in screen) != (index > 0) or button.get("aria-pressed") != ("false" if index else "true"):
        raise ValueError(f"Incorrect initial tour selection for {screen['src']}")
checksums = []
for platform, (name, executable, magic) in PACKAGES.items():
    if page.downloads.get(platform) != f"downloads/{name}":
        raise ValueError(f"Missing or incorrect {platform} download")
    path = SITE / "downloads" / name
    check_archive(path, executable, magic)
    checksums.append(f"{hashlib.sha256(path.read_bytes()).hexdigest()}  {name}\n")
(SITE / "downloads/SHA256SUMS.txt").write_text("".join(checksums))

page.links.extend(re.findall(r'url\("([^"]+)"\)', (SITE / "style.css").read_text()))
for link in page.links:
    url = urlsplit(link)
    if url.scheme:
        continue
    if url.path:
        if not (SITE / url.path).is_file():
            raise ValueError(f"Missing asset: {link}")
    elif url.fragment not in page.ids:
        raise ValueError(f"Missing target: {link}")
print("Checked site links and desktop archives. Wrote SHA256SUMS.txt.")
