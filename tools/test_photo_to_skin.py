#!/usr/bin/env python3
"""
Verification test suite for tools/photo_to_skin.py.

Run via:
  python -m unittest discover -s tools -p "test_*.py"
or:
  python tools/test_photo_to_skin.py

Synthesizes realistic test photos in a scratch directory and tests:
1. Full-body standing human (1:7 head-to-height ratio on a noisy two-tone wall+floor
   background, hair, face, jacket, jeans, sneakers) -> chibi re-proportioning,
   red sneaker preservation, clean cheeks, valid JSON, and PNG `tEXt` round-trip.
2. Close-up portrait photo -> auto portrait framing, synthesized chibi torso + feet,
   valid JSON & card round-trip.
3. Pet/animal photo + `--smoke-prop` CLI flag -> auto pet framing, animated cig/ember/smoke
   motion.parts, valid JSON & card round-trip.
4. Pre-masked transparent RGBA PNG passthrough & `--bbox` crop support.
5. Sitting Siamese cat transparent PNG with tall asymmetric ears (h/w >= 1.5), deep
   transparent gap between ears, dark brown face mask (OKLab L < 0.25), and vivid blue eyes ->
   EDT cranium/neck detection, already-chibi guard (both auto and --mode full), bilateral
   painted-eye detection & foreground-only socket inpainting, dark faceTone, sky-blue iris,
   preserved transparent ear gap, cranium-crown attach.head, and 0 errors/warnings.
"""

from __future__ import annotations

import json
import struct
import subprocess
import sys
import unittest
from pathlib import Path
from typing import Dict

import numpy as np
from PIL import Image, ImageDraw

TOOLS_DIR = Path(__file__).resolve().parent
if str(TOOLS_DIR) not in sys.path:
    sys.path.insert(0, str(TOOLS_DIR))

import photo_to_skin as p2s  # noqa: E402

SCRATCH_DIR = Path(
    r"C:\Users\Mikel\.gemini\antigravity\brain\90e1ee0f-615e-484e-a90d-fc3eef16a227\scratch\photo_to_skin_tests"
)


def read_png_text_chunks(png_path: Path) -> Dict[str, str]:
    """Parse raw PNG binary chunks to strictly verify an uncompressed `tEXt` chunk exists."""
    data = png_path.read_bytes()
    assert data[:8] == b"\x89PNG\r\n\x1a\n", "Not a valid PNG signature"
    pos = 8
    chunks: Dict[str, str] = {}
    while pos + 8 <= len(data):
        length = struct.unpack(">I", data[pos : pos + 4])[0]
        ctype = data[pos + 4 : pos + 8]
        cdata = data[pos + 8 : pos + 8 + length]
        pos += 12 + length
        if ctype == b"tEXt":
            nul = cdata.find(b"\x00")
            if nul != -1:
                key = cdata[:nul].decode("latin1")
                val = cdata[nul + 1 :].decode("utf-8")
                chunks[key] = val
    return chunks


def make_full_body_human_photo(out_path: Path) -> Path:
    """
    Generate a realistic 320x520 full-body standing human photo (~1:7 head-to-height ratio)
    on a noisy two-tone studio wall + wooden floor background:
    - Dark brown hair, warm peach skin, subtle eyes/mouth
    - Teal bomber jacket with light shirt underneath
    - Blue denim jeans with leg gap
    - Red/white sneakers planted near the bottom
    """
    W, H = 320, 520
    rng = np.random.default_rng(101)

    arr = np.zeros((H, W, 3), dtype=np.float32)
    floor_y = int(H * 0.78)
    for y in range(floor_y):
        t = y / floor_y
        arr[y, :, 0] = 212 - 18 * t
        arr[y, :, 1] = 218 - 14 * t
        arr[y, :, 2] = 228 - 10 * t
    for y in range(floor_y, H):
        t = (y - floor_y) / max(1, H - floor_y)
        arr[y, :, 0] = 186 - 20 * t
        arr[y, :, 1] = 172 - 18 * t
        arr[y, :, 2] = 152 - 16 * t
    arr += rng.normal(0.0, 5.5, size=arr.shape)
    img = Image.fromarray(np.clip(arr, 0, 255).astype(np.uint8), mode="RGB")
    draw = ImageDraw.Draw(img)

    cx = W // 2
    draw.ellipse([cx - 27, 46, cx + 27, 102], fill=(54, 34, 24))
    draw.ellipse([cx - 22, 58, cx + 22, 108], fill=(232, 186, 152))
    draw.pieslice([cx - 26, 46, cx + 26, 92], start=180, end=360, fill=(58, 36, 25))
    draw.ellipse([cx - 11, 78, cx - 5, 84], fill=(42, 92, 148))
    draw.ellipse([cx + 5, 78, cx + 11, 84], fill=(42, 92, 148))
    draw.line([cx - 6, 96, cx + 6, 96], fill=(168, 92, 82), width=2)

    draw.rectangle([cx - 9, 106, cx + 9, 124], fill=(218, 172, 138))

    draw.rounded_rectangle([cx - 56, 122, cx + 56, 276], radius=22, fill=(28, 118, 132))
    draw.rectangle([cx - 14, 124, cx + 14, 274], fill=(236, 232, 218))
    draw.rounded_rectangle([cx - 66, 136, cx - 42, 272], radius=12, fill=(24, 102, 116))
    draw.rounded_rectangle([cx + 42, 136, cx + 66, 272], radius=12, fill=(24, 102, 116))
    draw.ellipse([cx - 64, 266, cx - 44, 290], fill=(228, 182, 148))
    draw.ellipse([cx + 44, 266, cx + 64, 290], fill=(228, 182, 148))

    draw.rectangle([cx - 42, 274, cx + 42, 314], fill=(44, 72, 128))
    draw.rectangle([cx - 40, 310, cx - 8, 448], fill=(40, 66, 120))
    draw.rectangle([cx + 8, 310, cx + 40, 448], fill=(40, 66, 120))

    draw.rounded_rectangle([cx - 46, 446, cx - 6, 474], radius=8, fill=(196, 48, 52))
    draw.rounded_rectangle([cx + 6, 446, cx + 46, 474], radius=8, fill=(196, 48, 52))
    draw.rectangle([cx - 46, 470, cx - 6, 480], fill=(242, 242, 246))
    draw.rectangle([cx + 6, 470, cx + 46, 480], fill=(242, 242, 246))

    final_arr = np.array(img, dtype=np.float32) + rng.normal(0.0, 2.5, size=(H, W, 3))
    out_img = Image.fromarray(np.clip(final_arr, 0, 255).astype(np.uint8), mode="RGB")
    out_path.parent.mkdir(parents=True, exist_ok=True)
    out_img.save(out_path)
    return out_path


def make_portrait_photo(out_path: Path) -> Path:
    """Generate a realistic 300x300 close-up portrait photo on a soft blue-gray backdrop."""
    W, H = 300, 300
    rng = np.random.default_rng(202)
    arr = np.zeros((H, W, 3), dtype=np.float32)
    for y in range(H):
        t = y / H
        arr[y, :, 0] = 66 + 18 * t
        arr[y, :, 1] = 84 + 22 * t
        arr[y, :, 2] = 114 + 26 * t
    arr += rng.normal(0.0, 4.0, size=arr.shape)
    img = Image.fromarray(np.clip(arr, 0, 255).astype(np.uint8), mode="RGB")
    draw = ImageDraw.Draw(img)

    cx, cy = W // 2, H // 2 + 6
    draw.ellipse([cx - 98, cy - 110, cx + 98, cy + 72], fill=(132, 56, 36))
    draw.ellipse([cx - 88, cy - 18, cx - 64, cy + 26], fill=(226, 176, 144))
    draw.ellipse([cx + 64, cy - 18, cx + 88, cy + 26], fill=(226, 176, 144))
    draw.ellipse([cx - 74, cy - 78, cx + 74, cy + 88], fill=(238, 192, 160))
    draw.pieslice([cx - 86, cy - 106, cx + 86, cy - 14], start=180, end=360, fill=(144, 62, 38))
    draw.ellipse([cx - 38, cy - 14, cx - 16, cy + 8], fill=(46, 134, 88))
    draw.ellipse([cx + 16, cy - 14, cx + 38, cy + 8], fill=(46, 134, 88))
    draw.arc([cx - 24, cy + 24, cx + 24, cy + 54], start=10, end=170, fill=(176, 86, 84), width=4)
    draw.rounded_rectangle([cx - 72, cy + 82, cx + 72, H - 10], radius=16, fill=(78, 52, 138))

    out_path.parent.mkdir(parents=True, exist_ok=True)
    img.save(out_path)
    return out_path


def make_pet_photo(out_path: Path) -> Path:
    """Generate a cute 320x260 orange-tabby cat photo sitting on a soft green studio mat."""
    W, H = 320, 260
    rng = np.random.default_rng(303)
    arr = np.zeros((H, W, 3), dtype=np.float32)
    arr[:, :, 0] = 178
    arr[:, :, 1] = 214
    arr[:, :, 2] = 186
    arr += rng.normal(0.0, 4.5, size=arr.shape)
    img = Image.fromarray(np.clip(arr, 0, 255).astype(np.uint8), mode="RGB")
    draw = ImageDraw.Draw(img)

    cx = W // 2
    draw.ellipse([cx - 84, 114, cx + 84, 232], fill=(224, 132, 52))
    draw.ellipse([cx - 42, 146, cx + 42, 224], fill=(248, 232, 206))
    draw.ellipse([cx - 66, 46, cx + 66, 152], fill=(232, 140, 58))
    draw.polygon([(cx - 58, 76), (cx - 48, 22), (cx - 18, 58)], fill=(216, 122, 46))
    draw.polygon([(cx + 58, 76), (cx + 48, 22), (cx + 18, 58)], fill=(216, 122, 46))
    draw.polygon([(cx - 48, 68), (cx - 44, 34), (cx - 26, 58)], fill=(242, 168, 162))
    draw.polygon([(cx + 48, 68), (cx + 44, 34), (cx + 26, 58)], fill=(242, 168, 162))
    for sx in (-12, 0, 12):
        draw.rectangle([cx + sx - 3, 52, cx + sx + 3, 74], fill=(166, 78, 26))
    draw.rounded_rectangle([cx - 60, 208, cx - 22, 234], radius=10, fill=(248, 232, 206))
    draw.rounded_rectangle([cx + 22, 208, cx + 60, 234], radius=10, fill=(248, 232, 206))

    out_path.parent.mkdir(parents=True, exist_ok=True)
    img.save(out_path)
    return out_path


def make_transparent_object_png(out_path: Path) -> Path:
    """Generate a pre-masked transparent RGBA retro CRT robot/monitor PNG."""
    W, H = 220, 220
    img = Image.new("RGBA", (W, H), (0, 0, 0, 0))
    draw = ImageDraw.Draw(img)
    draw.rounded_rectangle([34, 42, 186, 178], radius=18, fill=(92, 108, 134, 255))
    draw.rounded_rectangle([50, 58, 170, 144], radius=8, fill=(24, 36, 56, 255))
    draw.rectangle([70, 178, 150, 198], fill=(64, 76, 98, 255))
    draw.rectangle([104, 18, 116, 42], fill=(238, 186, 62, 255))
    out_path.parent.mkdir(parents=True, exist_ok=True)
    img.save(out_path)
    return out_path


def make_siamese_cat_sticker_png(out_path: Path) -> Path:
    """
    Generate a sitting Siamese cat transparent sticker PNG (h/w >= 1.55):
    - Tall pointed asymmetric ears (y=12..106) with a deep transparent gap between them
    - Solid rounded cranium (y=96..196) with dark chocolate-brown Siamese mask (OKLab L < 0.25)
    - Vivid sky-blue painted eyes (#74adca) inside the dark brown mask
    - Cream sitting body (y=192..328) with dark chocolate paws & subtle neck pinch
    """
    W, H = 240, 350
    img = Image.new("RGBA", (W, H), (0, 0, 0, 0))
    draw = ImageDraw.Draw(img)

    cx = W // 2
    cream = (232, 218, 196, 255)
    cream_shade = (206, 188, 162, 255)
    dark_mask = (44, 28, 20, 255)       # OKLab L ~ 0.205 < 0.25!
    dark_ear = (52, 34, 24, 255)
    inner_ear = (106, 74, 62, 255)
    blue_iris = (116, 173, 202, 255)    # #74adca vivid Siamese sky-blue
    pupil_dark = (22, 28, 36, 255)

    # 1. Sitting cream body (y=194..332, width ~148 -> total fg bbox ~160x320, h/w ~2.0!)
    draw.ellipse([cx - 72, 194, cx + 72, 330], fill=cream)
    draw.ellipse([cx - 56, 224, cx + 56, 326], fill=cream_shade)
    # Dark chocolate paws planted at bottom
    draw.rounded_rectangle([cx - 50, 298, cx - 14, 332], radius=10, fill=dark_ear)
    draw.rounded_rectangle([cx + 14, 298, cx + 50, 332], radius=10, fill=dark_ear)

    # 2. Narrow neck pinch connecting cranium to body
    draw.rectangle([cx - 34, 182, cx + 34, 208], fill=cream)

    # 3. Tall pointed ASYMMETRIC ears with a deep transparent gap between them!
    # Left ear taller (tip at y=12), right ear slightly shorter & angled (tip at y=26)
    draw.polygon([(cx - 64, 126), (cx - 54, 12), (cx - 16, 102)], fill=dark_ear)
    draw.polygon([(cx + 64, 128), (cx + 56, 26), (cx + 18, 102)], fill=dark_ear)
    draw.polygon([(cx - 54, 114), (cx - 48, 36), (cx - 24, 100)], fill=inner_ear)
    draw.polygon([(cx + 54, 114), (cx + 48, 46), (cx + 26, 100)], fill=inner_ear)

    # 4. Solid rounded cranium (y=96..196, radius ~50-60)
    draw.ellipse([cx - 66, 96, cx + 66, 196], fill=cream)
    # Dark chocolate-brown Siamese face mask (OKLab L < 0.25) covering central face & eye region
    draw.ellipse([cx - 56, 108, cx + 56, 190], fill=dark_mask)

    # 5. Two vivid sky-blue painted eyes inside the dark brown face mask (slight 1px natural tilt)
    draw.ellipse([cx - 36, 134, cx - 14, 156], fill=blue_iris)
    draw.ellipse([cx + 14, 136, cx + 36, 158], fill=blue_iris)
    draw.ellipse([cx - 28, 141, cx - 22, 149], fill=pupil_dark)
    draw.ellipse([cx + 22, 143, cx + 28, 151], fill=pupil_dark)

    out_path.parent.mkdir(parents=True, exist_ok=True)
    img.save(out_path)
    return out_path


def assert_common_skin_contracts(skin: Dict, card_path: Path, expected_id: str) -> None:
    errors, warnings = p2s.validate_skin(skin)
    assert not errors, f"Validation errors for {expected_id}: {errors}"
    assert not warnings, f"Validation warnings for {expected_id}: {warnings}"
    assert skin["id"] == expected_id
    assert skin["format"] == "companion-skin/1"
    assert 9 <= len(skin["colors"]) <= 14, f"Expected 9..14 palette colors, got {len(skin['colors'])}"

    fb = skin["sprites"]["faceBase"]
    fb_frames = fb["frames"]
    expected_poses = ("base", "idle2", "bounce", "happy", "sleep", "angry", "poseWaveA", "poseWaveB")
    for p in expected_poses:
        assert p in fb_frames, f"Missing pose {p}"
    base_h = len(fb_frames["base"])
    base_w = len(fb_frames["base"][0])
    assert base_w <= 118 and base_h <= 96, f"faceBase too large: {base_w}x{base_h}"

    base_bot = max(y for y, row in enumerate(fb_frames["base"]) if any(ch != "." for ch in row))
    for p in expected_poses:
        rows = fb_frames[p]
        assert len(rows) == base_h and len(rows[0]) == base_w
        p_bot = max(y for y, row in enumerate(rows) if any(ch != "." for ch in row))
        assert p_bot == base_bot, f"Pose {p} bottom row drifted: {p_bot} vs {base_bot}"

    assert len(skin["eyes"]["frames"]) == 17
    assert len(skin["sprites"]["mouth"]["frames"]) == 15
    assert "on" in skin["sprites"]["headphones"]["frames"]
    assert len(skin["motion"]["reactions"]) == 36
    assert len(skin["motion"]["idleGestures"]) >= 6

    assert card_path.exists(), f"Trading card not written: {card_path}"
    with Image.open(card_path) as cim:
        assert cim.size == (360, 460), f"Unexpected card dimensions: {cim.size}"
        assert "pixelpal-skin" in cim.info, "Pillow did not read 'pixelpal-skin' metadata"
        parsed_pil = json.loads(cim.info["pixelpal-skin"])
        assert parsed_pil["id"] == skin["id"]

    raw_chunks = read_png_text_chunks(card_path)
    assert "pixelpal-skin" in raw_chunks, "Raw PNG missing uncompressed tEXt 'pixelpal-skin' chunk!"
    parsed_raw = json.loads(raw_chunks["pixelpal-skin"])
    assert parsed_raw == skin, "Round-tripped PNG tEXt skin JSON does not match generated JSON!"


class TestPhotoToSkin(unittest.TestCase):
    @classmethod
    def setUpClass(cls) -> None:
        SCRATCH_DIR.mkdir(parents=True, exist_ok=True)

    def test_0_exact_edt_2d(self) -> None:
        """Verify compute_edt_2d matches brute-force Euclidean distance exactly."""
        mask = np.zeros((15, 17), dtype=bool)
        mask[3:12, 4:13] = True
        mask[7, 8] = False  # Interior hole
        edt = p2s.compute_edt_2d(mask)

        # Brute-force ground truth (with 1px exterior border)
        padded = np.pad(mask, 1, mode="constant", constant_values=False)
        bg_ys, bg_xs = np.nonzero(~padded)
        for y in range(mask.shape[0]):
            for x in range(mask.shape[1]):
                d_true = float(np.min(np.hypot(bg_ys - (y + 1), bg_xs - (x + 1))))
                self.assertAlmostEqual(float(edt[y, x]), d_true, places=4)

    def test_1_full_body_human_chibi(self) -> None:
        photo = make_full_body_human_photo(SCRATCH_DIR / "human_full.png")
        out_json = SCRATCH_DIR / "human_full.json"
        out_card = SCRATCH_DIR / "human_full.card.png"

        res = p2s.generate_skin_from_photo(
            input_path=photo,
            output_json=out_json,
            card_path=out_card,
            skin_id="chibi-alex",
            skin_name="Chibi Alex",
            author="Test Suite",
            mode="auto",
            rembg_mode="off",
        )
        self.assertEqual(res["mode"], "full")
        skin = res["skin"]
        assert_common_skin_contracts(skin, out_card, "chibi-alex")

        fb = skin["sprites"]["faceBase"]
        rows = fb["frames"]["base"]
        non_empty_ys = [y for y, r in enumerate(rows) if any(ch != "." for ch in r)]
        top_y, bot_y = non_empty_ys[0], non_empty_ys[-1]
        total_h = bot_y - top_y + 1
        eye_y_in_sprite = fb["anchor"][1] + skin["layout"]["eyeOffset"][1]
        eye_rel_frac = (eye_y_in_sprite - top_y) / total_h
        self.assertTrue(
            0.20 <= eye_rel_frac <= 0.42,
            f"Expected chibi eye position around 20%..42% from head top, got {eye_rel_frac:.2%}",
        )

        # Warm peach face survived foreground segmentation
        fr, fg_c, fb_c = p2s.hex_to_rgb(skin["colors"]["face"])
        self.assertTrue(fr > fb_c + 30 and fr > 170, f"Expected warm peach face, got {skin['colors']['face']}")

        # Vivid red sneakers preserved by high-chroma minority accent reservation
        fb_keys = fb["keys"]
        red_chars = [
            ch for ch, cname in fb_keys.items()
            if cname in skin["colors"]
            and (lambda r, g, b: r >= 145 and r - g >= 55 and r - b >= 55)(*p2s.hex_to_rgb(skin["colors"][cname]))
        ]
        self.assertTrue(red_chars, f"Expected vivid red sneaker color preserved: {skin['colors']}")
        bottom_shoe_rows = rows[max(0, bot_y - 8) : bot_y + 1]
        self.assertTrue(any(ch in row for row in bottom_shoe_rows for ch in red_chars))

        # Zero stray teal jacket pixels in head/cheek rows
        teal_chars = [
            ch for ch, cname in fb_keys.items()
            if cname in skin["colors"]
            and (lambda r, g, b: g >= 80 and b >= 85 and g > r + 35)(*p2s.hex_to_rgb(skin["colors"][cname]))
        ]
        head_rows = rows[top_y : top_y + int(total_h * 0.44)]
        self.assertFalse(any(ch in row for row in head_rows for ch in teal_chars))

        # Animation::draw_body rigid zone covers eyes & mouth
        ay = fb["anchor"][1]
        fh = len(rows)
        rigid_bottom = ay + 0.36 * (fh - ay)
        mouth_y_in_sprite = ay + skin["layout"]["mouthOffset"][1]
        self.assertLessEqual(mouth_y_in_sprite, rigid_bottom + 4)

    def test_2_portrait_torso_synthesis(self) -> None:
        photo = make_portrait_photo(SCRATCH_DIR / "portrait_maya.png")
        out_json = SCRATCH_DIR / "portrait_maya.json"
        out_card = SCRATCH_DIR / "portrait_maya.card.png"

        res = p2s.generate_skin_from_photo(
            input_path=photo,
            output_json=out_json,
            card_path=out_card,
            skin_id="maya-portrait",
            skin_name="Maya",
            author="Test Suite",
            mode="auto",
            rembg_mode="off",
        )
        self.assertEqual(res["mode"], "portrait")
        skin = res["skin"]
        assert_common_skin_contracts(skin, out_card, "maya-portrait")

        fb = skin["sprites"]["faceBase"]
        rows = fb["frames"]["base"]
        non_empty_ys = [y for y, r in enumerate(rows) if any(ch != "." for ch in r)]
        bot_y = non_empty_ys[-1]
        mouth_y = fb["anchor"][1] + skin["layout"]["mouthOffset"][1]
        self.assertGreaterEqual(bot_y - mouth_y, 24)

    def test_3_pet_with_smoke_prop_cli(self) -> None:
        photo = make_pet_photo(SCRATCH_DIR / "tabby_cat.png")
        out_json = SCRATCH_DIR / "tabby_cat.json"
        out_card = SCRATCH_DIR / "tabby_cat.card.png"

        cmd = [
            sys.executable,
            str(TOOLS_DIR / "photo_to_skin.py"),
            str(photo),
            "-o",
            str(out_json),
            "--card",
            str(out_card),
            "--id",
            "cool-tabby",
            "--name",
            "Cool Tabby",
            "--author",
            "CLI Test",
            "--smoke-prop",
            "--rembg",
            "off",
        ]
        proc = subprocess.run(cmd, capture_output=True, text=True, check=False)
        self.assertEqual(proc.returncode, 0, f"CLI failed:\n{proc.stdout}\n{proc.stderr}")

        skin = json.loads(out_json.read_text(encoding="utf-8"))
        assert_common_skin_contracts(skin, out_card, "cool-tabby")

        part_names = [p["sprite"] for p in skin["motion"]["parts"]]
        self.assertIn("tail", part_names)
        self.assertEqual(skin["motion"]["style"], "bouncy")
        for req in ("cig", "ember", "smoke0", "smoke1", "smoke2"):
            self.assertIn(req, part_names)
            self.assertIn(req, skin["sprites"])
        self.assertLessEqual(len(skin["motion"]["parts"]), 16)

    def test_4_transparent_alpha_and_bbox(self) -> None:
        photo = make_transparent_object_png(SCRATCH_DIR / "crt_bot.png")
        out_json = SCRATCH_DIR / "crt_bot.json"
        out_card = SCRATCH_DIR / "crt_bot.card.png"

        res = p2s.generate_skin_from_photo(
            input_path=photo,
            output_json=out_json,
            card_path=out_card,
            skin_id="crt-bot",
            skin_name="CRT Bot",
            mode="auto",
            bbox=(10, 10, 200, 200),
            rembg_mode="off",
        )
        skin = res["skin"]
        assert_common_skin_contracts(skin, out_card, "crt-bot")
        self.assertEqual(res["mode"], "object")
        self.assertEqual(skin["motion"]["style"], "rigid")

    def test_5_siamese_cat_tall_ears_dark_mask(self) -> None:
        """
        Regression test for tall-eared pet/sticker PNGs (h/w >= 1.5, deep transparent gap
        between asymmetric ears, dark brown face mask OKLab L < 0.25, vivid sky-blue eyes).
        """
        photo = make_siamese_cat_sticker_png(SCRATCH_DIR / "siamese_cat.png")
        out_json = SCRATCH_DIR / "siamese_cat.json"
        out_card = SCRATCH_DIR / "siamese_cat.card.png"

        res = p2s.generate_skin_from_photo(
            input_path=photo,
            output_json=out_json,
            card_path=out_card,
            skin_id="siamese-cat",
            skin_name="Siamese Cat",
            author="Test Suite",
            mode="auto",
            rembg_mode="off",
        )
        skin = res["skin"]
        assert_common_skin_contracts(skin, out_card, "siamese-cat")

        # 1. Must auto-detect as "pet" (NOT "full" human despite h/w >= 1.5!)
        self.assertEqual(res["mode"], "pet")

        fb = skin["sprites"]["faceBase"]
        rows = fb["frames"]["base"]
        ax, ay = fb["anchor"]
        eox, eoy = skin["layout"]["eyeOffset"]
        eye_y = ay + eoy
        eye_lx = ax - eox
        eye_rx = ax + eox

        non_empty_ys = [y for y, r in enumerate(rows) if any(ch != "." for ch in r)]
        top_y, bot_y = non_empty_ys[0], non_empty_ys[-1]
        total_h = bot_y - top_y + 1

        # 2. Eyes must sit on the actual cranium face (well below ear tips, ~36%..58% from top),
        #    NEVER up between the tall ears!
        eye_rel_frac = (eye_y - top_y) / total_h
        self.assertTrue(
            0.34 <= eye_rel_frac <= 0.58,
            f"Siamese eyes landed at {eye_rel_frac:.1%} from top (expected 34%..58% on cranium, not in ears!)",
        )
        # Both eye centers AND nose bridge must lie strictly on solid foreground pixels
        self.assertNotEqual(rows[eye_y][ax], ".", "Nose bridge between eyes must be on solid cranium!")
        self.assertNotEqual(rows[eye_y][eye_lx], ".", "Left eye center must be on solid cranium!")
        self.assertNotEqual(rows[eye_y][eye_rx], ".", "Right eye center must be on solid cranium!")

        # 3. Deep transparent gap between the tall asymmetric ears MUST remain transparent `.`!
        ear_mid_y = top_y + max(6, int(round(total_h * 0.14)))
        self.assertEqual(
            rows[ear_mid_y][ax],
            ".",
            f"Expected transparent `.` ear gap at y={ear_mid_y}, x={ax}, got {rows[ear_mid_y][ax]!r}",
        )
        # And both tall ears must still exist to the left & right of the gap!
        self.assertTrue(any(ch != "." for ch in rows[ear_mid_y][:ax]), "Left tall ear missing!")
        self.assertTrue(any(ch != "." for ch in rows[ear_mid_y][ax + 1 :]), "Right tall ear missing!")

        # 4. Dark-mask faceTone: colors["face"] MUST be dark brown (OKLab L < 0.35), NOT bright tan/cream!
        face_rgb = p2s.hex_to_rgb(skin["colors"]["face"])
        face_lab = p2s.rgb_to_oklab(np.array(face_rgb, dtype=np.float32))
        self.assertLess(
            float(face_lab[0]),
            0.35,
            f"Expected dark brown Siamese faceTone (OKLab L < 0.35), got {skin['colors']['face']} (L={face_lab[0]:.3f})",
        )

        # 5. Vivid sky-blue iris detected and wired into pupil!
        self.assertIn("iris", skin["colors"], f"Expected sky-blue 'iris' in colors: {skin['colors']}")
        ir, ig, ib = p2s.hex_to_rgb(skin["colors"]["iris"])
        self.assertTrue(
            ib > ir + 20 and ib >= 130,
            f"Expected sky-blue iris color, got {skin['colors']['iris']} ({ir},{ig},{ib})",
        )
        self.assertEqual(skin["sprites"]["pupil"]["keys"]["o"], "iris")

        # 6. attach.head must sit at cranium crown (strictly below the tall ear tips!)
        head_attach_y = ay + skin["attach"]["head"][1]
        self.assertGreater(
            head_attach_y,
            top_y + 8,
            f"attach.head y={head_attach_y} should sit at cranium crown below ear tips top_y={top_y}",
        )

        # 7. Even if --mode full is forced, already-chibi guard must NOT stretch the ears into a human head!
        out_json_forced = SCRATCH_DIR / "siamese_cat_forced_full.json"
        out_card_forced = SCRATCH_DIR / "siamese_cat_forced_full.card.png"
        res_forced = p2s.generate_skin_from_photo(
            input_path=photo,
            output_json=out_json_forced,
            card_path=out_card_forced,
            skin_id="siamese-forced",
            skin_name="Siamese Forced",
            mode="full",
            rembg_mode="off",
        )
        skin_f = res_forced["skin"]
        assert_common_skin_contracts(skin_f, out_card_forced, "siamese-forced")
        fb_f = skin_f["sprites"]["faceBase"]
        rows_f = fb_f["frames"]["base"]
        non_empty_f = [y for y, r in enumerate(rows_f) if any(ch != "." for ch in r)]
        eye_y_f = fb_f["anchor"][1] + skin_f["layout"]["eyeOffset"][1]
        ear_mid_f = non_empty_f[0] + max(6, int(round((non_empty_f[-1] - non_empty_f[0] + 1) * 0.14)))
        self.assertEqual(rows_f[ear_mid_f][fb_f["anchor"][0]], ".", "Forced --mode full painted into ear gap!")
        self.assertNotEqual(rows_f[eye_y_f][fb_f["anchor"][0]], ".", "Forced --mode full misplaced eyes!")


if __name__ == "__main__":
    unittest.main(verbosity=2)
