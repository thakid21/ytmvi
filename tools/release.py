"""Builds a clean release package of YTMVI (YouTube Music Premium for GTA VI).

  python tools/release.py [--wait]

Builds into target/dist with path remapping so no local username or home directory leaks into the
compiled .asi, verifies it is clean, and packs dist/ytmvi-<version>.zip with SHA-256 digests.
"""
import hashlib, os, re, subprocess, sys, time, zipfile
from pathlib import Path

HERE = Path(__file__).resolve().parent.parent
NAME = "ytm_radio"

INSTALL = """YTMVI {version} — YouTube Music Premium for GTA VI (AGPL-3.0-only fork of AuxVI)

Unofficial, and at your own risk: read DISCLAIMER.txt beside this file first.

WHAT YOU NEED
  - GTA VI (Xbox Series build 1.0.2.1) running on Windows via Vodka Continued (latest).
  - VISE loader (runner bundle 1.1.0 or newer) installed beside vodka-continued.exe.
  - A legitimate YouTube Music Premium account, signed in once via Microsoft Edge or Google Chrome.

INSTALL
  1. Close the game.
  2. Unpack this zip into the folder that holds vodka-continued.exe so the plugin lies at:
       plugins\\{name}.asi
  3. Keep DLSS / FSR Frame Generation working in vise.ini under [vise]:
       enable_overlay = false
       frame_gen_compat = safe
     YTMVI draws exclusively through native game textures/sprites (zero DX12 overlay).
  4. Start GTA VI, get in a vehicle, hold the radio button (D-pad Left), select "YouTube Music",
     press Right Stick (or Home) to open the panel -> Settings -> press A / Enter on
     "YouTube Music Premium" once to sign in to your account, close the browser window, and play.
  5. Adjust Volume boost, On vehicle exit, CPU & RAM (pause), Headphones on foot, Driving widget,
     and Phone app live inside the Settings tab.

REMOVE
  Delete plugins\\{name}.asi, plugins\\{name}.ini, and plugins\\{name}\\.

Licensed under GNU Affero General Public License v3.0 only (LICENSE.txt).
Based on AuxVI (https://github.com/MenfaMAN/auxvi) and ViceRadio (https://git.gtahub.st/EmberReD/viceradio).
"""


def running():
    there = subprocess.run(["tasklist", "/NH", "/FO", "CSV"], capture_output=True, text=True).stdout.lower()
    return any(f'"{name}"' in there for name in ("vodka-continued.exe", "vodka.exe", "larp.exe", "victory-amd.exe"))


def personal(data):
    home = Path.home()
    paths = {str(home).lower(), str(home).replace("\\", "/").lower()}
    names = {home.name.lower(), os.environ.get("USERNAME", "").lower()}
    words = [w for w in paths if len(w) >= 4] + [w for w in names if len(w) >= 4]
    low = data.lower()
    return any(w.encode("utf-8") in low or w.encode("utf-16-le") in low for w in words)


def main():
    if running() and "--force" not in sys.argv:
        if "--wait" not in sys.argv:
            sys.exit("the game is running: close it, or pass --wait / --force")
        print("waiting for the game to be closed", flush=True)
        while running():
            time.sleep(20)
        time.sleep(20)
    version = re.search(r'^version = "([^"]+)"', (HERE / "plugin" / "Cargo.toml").read_text(encoding="utf-8"), re.M).group(1)
    home = Path.home()
    cargo_home = Path(os.environ.get("CARGO_HOME") or home / ".cargo")
    rustup_home = Path(os.environ.get("RUSTUP_HOME") or home / ".rustup")
    remap = [(HERE, "."), (cargo_home, "cargo"), (rustup_home, "rustup"), (home, "home")]
    flags = [f"--remap-path-prefix={path}={to}" for path, to in remap] + ["-C", "link-arg=/PDBALTPATH:%_PDB%"]
    target = HERE / "target" / "dist"
    env = dict(os.environ, CARGO_TARGET_DIR=str(target), CARGO_ENCODED_RUSTFLAGS="\x1f".join(flags))
    env.pop("RUSTFLAGS", None)
    built = subprocess.run(["cargo", "build", "--release", "--lib"], cwd=HERE / "plugin", env=env)
    plugin = target / "release" / f"{NAME}.dll"
    if built.returncode != 0 or not plugin.is_file():
        sys.exit("the build failed: see lines above")
    data = plugin.read_bytes()
    if personal(data):
        sys.exit(f"{plugin} still holds this PC's user name or home folder: nothing was packed")
    mark = f"YTMVI plugin version {version};"
    if mark.encode() not in data:
        sys.exit(f'{plugin} does not hold "{mark}": nothing was packed')
    files = {
        f"plugins/{NAME}.asi": data,
        f"plugins/{NAME}/LICENSE.txt": (HERE / "plugin" / "LICENSE").read_bytes(),
        f"plugins/{NAME}/DISCLAIMER.txt": (HERE / "DISCLAIMER.md").read_bytes(),
        f"plugins/{NAME}/INSTALL.txt": INSTALL.format(version=version, name=NAME).replace("\n", "\r\n").encode(),
    }
    out = HERE / "dist" / f"ytmvi-{version}.zip"
    out.parent.mkdir(exist_ok=True)
    with zipfile.ZipFile(out, "w", zipfile.ZIP_DEFLATED, compresslevel=9) as packed:
        for name, content in files.items():
            packed.writestr(zipfile.ZipInfo(name, (2026, 1, 1, 0, 0, 0)), content, zipfile.ZIP_DEFLATED)
    print(f"{out}: {out.stat().st_size} bytes, {len(files)} files")
    print(f"sha256 {hashlib.sha256(out.read_bytes()).hexdigest()}  {out.name}")
    print(f"sha256 {hashlib.sha256(data).hexdigest()}  plugins/{NAME}.asi")


if __name__ == "__main__":
    main()
