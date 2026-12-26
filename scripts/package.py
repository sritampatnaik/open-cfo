"""Package a built desktop executable for the landing page, without user data."""
import argparse
import plistlib
import shutil
import subprocess
import tarfile
import tempfile
import zipfile
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
OUTPUT = ROOT / "target" / "downloads"


def package_mac(binary):
    # Preserve the bundle's permissions and ad-hoc code signature in the ZIP.
    subprocess.run(["lipo", "-verify_arch", "arm64", binary], check=True)
    with tempfile.TemporaryDirectory() as tmp:
        app = Path(tmp) / "Open CFO.app"
        contents = app / "Contents"
        (contents / "MacOS").mkdir(parents=True)
        (contents / "Resources").mkdir()
        shutil.copy2(binary, contents / "MacOS/OpenCFO")
        shutil.copyfile(ROOT / "LICENSE", contents / "Resources/LICENSE")
        icons = Path(tmp) / "OpenCFO.iconset"
        icons.mkdir()
        for size in [16, 32, 128, 256, 512]:
            for scale, suffix in [(1, ""), (2, "@2x")]:
                subprocess.run([
                    "sips", "-s", "format", "png", "-Z", str(size * scale),
                    ROOT / "site/mark.svg", "--out", icons / f"icon_{size}x{size}{suffix}.png",
                ], check=True)
        subprocess.run(["iconutil", "-c", "icns", icons, "-o", contents / "Resources/OpenCFO.icns"], check=True)
        (contents / "Info.plist").write_bytes(plistlib.dumps({
            "CFBundleExecutable": "OpenCFO",
            "CFBundleIconFile": "OpenCFO.icns",
            "CFBundleIdentifier": "io.github.sritampatnaik.OpenCFO",
            "CFBundleName": "Open CFO",
            "CFBundlePackageType": "APPL",
            "CFBundleShortVersionString": "0.1.0",
            "CFBundleVersion": "1",
            "LSMinimumSystemVersion": "14.0",
            "NSHighResolutionCapable": True,
        }))
        subprocess.run(["codesign", "--sign", "-", app], check=True)
        subprocess.run(["codesign", "--verify", "--strict", app], check=True)
        subprocess.run(["ditto", "-c", "-k", "--keepParent", app,
                        OUTPUT / "OpenCFO-mac-arm64.zip"], check=True)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("platform", choices=["mac", "windows", "linux"])
    parser.add_argument("binary", type=Path)
    args = parser.parse_args()
    OUTPUT.mkdir(parents=True, exist_ok=True)
    if args.platform == "mac":
        package_mac(args.binary)
    elif args.platform == "windows":
        with zipfile.ZipFile(OUTPUT / "OpenCFO-windows-x64.zip", "w", zipfile.ZIP_DEFLATED) as archive:
            archive.write(args.binary, "OpenCFO.exe")
            archive.write(ROOT / "LICENSE", "LICENSE")
    else:
        with tarfile.open(OUTPUT / "OpenCFO-linux-x64.tar.gz", "w:gz") as archive:
            archive.add(args.binary, "open-cfo")
            archive.add(ROOT / "LICENSE", "LICENSE")


if __name__ == "__main__":
    main()
