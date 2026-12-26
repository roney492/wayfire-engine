"""Remake the README's animations from scripted runs of the engine.

Needs Pillow. From the repo root:  cargo build --release --example valley && python docs/animate.py
"""
import pathlib
import subprocess
import sys
import tempfile

from PIL import Image

ROOT = pathlib.Path(__file__).resolve().parent.parent
GAME = ROOT / "target" / "release" / "examples" / ("valley.exe" if sys.platform == "win32" else "valley")


def record(name, steps, frame_ms, first=()):
    """Run the steps, take a picture after each, and join the pictures into an animation."""
    with tempfile.TemporaryDirectory() as folder:
        lines = ["wait 40", *first]
        for number, step in enumerate(steps):
            lines += [step, f"shot {number:04}.png 1280x720"]
        script = pathlib.Path(folder, "script.txt")
        script.write_text("\n".join(lines), encoding="utf-8")
        subprocess.run([GAME, "--run", script], cwd=folder, check=True, stdout=subprocess.DEVNULL)
        frames = [
            Image.open(pathlib.Path(folder, f"{number:04}.png")).convert("RGB")
            for number in range(len(steps))
        ]
        out = ROOT / "docs" / f"{name}.webp"
        frames[0].save(out, save_all=True, append_images=frames[1:], duration=frame_ms, loop=0, quality=72, method=6)
        print(f"{out.name}: {len(frames)} frames, {out.stat().st_size / 1e6:.1f} MB")


# through the crates to the wall, then turn round to see what is left
record("walk", ["wait 3"] * 8 + ["forward+run 3"] * 44 + ["turn 10"] * 18 + ["wait 3"] * 10, 50)
# once round the valley
record("valley", ["turn 5"] * 72, 80)
# over the sand and into the water, then look along the shore
record(
    "lake",
    ["forward 5"] * 22 + ["stick right -0.3 0\nforward 5"] * 18 + ["stick right -0.3 0\nwait 5"] * 20,
    80,
    first=["put player -179.8 0.9 116.7 60", "wait 30"],
)
