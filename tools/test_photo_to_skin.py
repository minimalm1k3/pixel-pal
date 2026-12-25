#!/usr/bin/env python3
"""
Verification test suite for tools/photo_to_skin.py.

Synthesizes realistic test photos in a scratch directory and tests:
1. Full-body standing human (1:7 head-to-height ratio on a noisy two-tone wall+floor
   background, hair, face, jacket, jeans, sneakers) -> chibi re-proportioning,
   valid companion-skin/1 JSON, and PNG `tEXt` "pixelpal-skin" chunk round-trip.
2. Close-up portrait photo -> auto portrait framing, synthesized chibi torso + feet,
   valid JSON & card round-trip.
3. Pet/animal photo + `--smoke-prop` CLI flag -> auto pet framing, animated cig/ember/smoke
   motion.parts, valid JSON & card round-trip.
4. Pre-masked transparent RGBA PNG passthrough & `--bbox` crop support.
"""

from __future__ import annotations

import json
import struct
import subprocess
import sys
from pathlib import Path
from typing import Dict, List, Tuple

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

    # Noisy two-tone background: light cool-gray wall (top 78%) + warm beige floor (bottom 22%)
    arr = np.zeros((H, W, 3), dtype=np.float32)
    floor_y = int(H * 0.78)
    # Subtle vertical gradient on wall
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
    # Add realistic sensor noise
    arr += rng.normal(0.0, 5.5, size=arr.shape)
    img = Image.fromarray(np.clip(arr, 0, 255).astype(np.uint8), mode="RGB")
    draw = ImageDraw.Draw(img)

    # Human body: total height = 434 px (y=46..480), head height = 62 px -> 62/434 = 1:7.0!
    cx = W // 2
    # 1. Hair back & crown (y=46..102)
    draw.ellipse([cx - 27, 46, cx + 27, 102], fill=(54, 34, 24))
    # 2. Face oval (y=58..108, height 50, total head+hair = 62 px)
    draw.ellipse([cx - 22, 58, cx + 22, 108], fill=(232, 186, 152))
    # Hair bangs
    draw.pieslice([cx - 26, 46, cx + 26, 92], start=180, end=360, fill=(58, 36, 25))
    # Subtle photo eyes & mouth (to test face cutout cleaning!)
    draw.ellipse([cx - 11, 78, cx - 5, 84], fill=(42, 92, 148))
    draw.ellipse([cx + 5, 78, cx + 11, 84], fill=(42, 92, 148))
    draw.line([cx - 6, 96, cx + 6, 96], fill=(168, 92, 82), width=2)

    # 3. Neck (pinched width: 18 px vs 48 px head and 112 px shoulders!)
    draw.rectangle([cx - 9, 106, cx + 9, 124], fill=(218, 172, 138))

    # 4. Teal bomber jacket torso + arms (y=122..282)
    draw.rounded_rectangle([cx - 56, 122, cx + 56, 276], radius=22, fill=(28, 118, 132))
    # Inner cream t-shirt stripe
    draw.rectangle([cx - 14, 124, cx + 14, 274], fill=(236, 232, 218))
    # Jacket sleeves hanging at sides + hands
    draw.rounded_rectangle([cx - 66, 136, cx - 42, 272], radius=12, fill=(24, 102, 116))
    draw.rounded_rectangle([cx + 42, 136, cx + 66, 272], radius=12, fill=(24, 102, 116))
    draw.ellipse([cx - 64, 266, cx - 44, 290], fill=(228, 182, 148))
    draw.ellipse([cx + 44, 266, cx + 64, 290], fill=(228, 182, 148))

    # 5. Blue denim jeans (y=274..446) with clear gap between legs
    draw.rectangle([cx - 42, 274, cx + 42, 314], fill=(44, 72, 128))
    draw.rectangle([cx - 40, 310, cx - 8, 448], fill=(40, 66, 120))
    draw.rectangle([cx + 8, 310, cx + 40, 448], fill=(40, 66, 120))

    # 6. Red sneakers with white soles (y=446..480)
    draw.rounded_rectangle([cx - 46, 446, cx - 6, 474], radius=8, fill=(196, 48, 52))
    draw.rounded_rectangle([cx + 6, 446, cx + 46, 474], radius=8, fill=(196, 48, 52))
    draw.rectangle([cx - 46, 470, cx - 6, 480], fill=(242, 242, 246))
    draw.rectangle([cx + 6, 470, cx + 46, 480], fill=(242, 242, 246))

    # Add subtle texture noise over whole photo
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
    # Curly auburn hair silhouette
    draw.ellipse([cx - 98, cy - 110, cx + 98, cy + 72], fill=(132, 56, 36))
    # Ears
    draw.ellipse([cx - 88, cy - 18, cx - 64, cy + 26], fill=(226, 176, 144))
    draw.ellipse([cx + 64, cy - 18, cx + 88, cy + 26], fill=(226, 176, 144))
    # Face
    draw.ellipse([cx - 74, cy - 78, cx + 74, cy + 88], fill=(238, 192, 160))
    # Hair bangs across forehead
    draw.pieslice([cx - 86, cy - 106, cx + 86, cy - 14], start=180, end=360, fill=(144, 62, 38))
    # Green eyes & smile
    draw.ellipse([cx - 38, cy - 14, cx - 16, cy + 8], fill=(46, 134, 88))
    draw.ellipse([cx + 16, cy - 14, cx + 38, cy + 8], fill=(46, 134, 88))
    draw.arc([cx - 24, cy + 24, cx + 24, cy + 54], start=10, end=170, fill=(176, 86, 84), width=4)
    # Small sweater collar at very bottom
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
    # Fluffy orange cat body (wide, non-human aspect ratio)
    draw.ellipse([cx - 84, 114, cx + 84, 232], fill=(224, 132, 52))
    # Cream belly patch
    draw.ellipse([cx - 42, 146, cx + 42, 224], fill=(248, 232, 206))
    # Cat head
    draw.ellipse([cx - 66, 46, cx + 66, 152], fill=(232, 140, 58))
    # Pointy cat ears
    draw.polygon([(cx - 58, 76), (cx - 48, 22), (cx - 18, 58)], fill=(216, 122, 46))
    draw.polygon([(cx + 58, 76), (cx + 48, 22), (cx + 18, 58)], fill=(216, 122, 46))
    draw.polygon([(cx - 48, 68), (cx - 44, 34), (cx - 26, 58)], fill=(242, 168, 162))
    draw.polygon([(cx + 48, 68), (cx + 44, 34), (cx + 26, 58)], fill=(242, 168, 162))
    # Tabby forehead stripes
    for sx in (-12, 0, 12):
        draw.rectangle([cx + sx - 3, 52, cx + sx + 3, 74], fill=(166, 78, 26))
    # Paws at bottom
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


def assert_common_skin_contracts(skin: Dict, card_path: Path, expected_id: str) -> None:
    errors, warnings = p2s.validate_skin(skin)
    assert not errors, f"Validation errors for {expected_id}: {errors}"
    assert not warnings, f"Validation warnings for {expected_id}: {warnings}"
    assert skin["id"] == expected_id
    assert skin["format"] == "companion-skin/1"
    assert 9 <= len(skin["colors"]) <= 14, f"Expected 9..14 palette colors, got {len(skin['colors'])}"

    # Check all 8 poses exist, have identical dimensions <= 118x96, and identical grounded bottom row
    fb = skin["sprites"]["faceBase"]
    fb_frames = fb["frames"]
    expected_poses = ("base", "idle2", "bounce", "happy", "sleep", "angry", "poseWaveA", "poseWaveB")
    for p in expected_poses:
        assert p in fb_frames, f"Missing pose {p}"
    base_h = len(fb_frames["base"])
    base_w = len(fb_frames["base"][0])
    assert base_w <= 118 and base_h <= 96, f"faceBase too large: {base_w}x{base_h}"

    # Verify feet remain planted on exact same bottom row across all poses
    base_bot = max(y for y, row in enumerate(fb_frames["base"]) if any(ch != "." for ch in row))
    for p in expected_poses:
        rows = fb_frames[p]
        assert len(rows) == base_h and len(rows[0]) == base_w
        p_bot = max(y for y, row in enumerate(rows) if any(ch != "." for ch in row))
        assert p_bot == base_bot, f"Pose {p} bottom row drifted: {p_bot} vs {base_bot}"

    # Verify all 17 eyes, asymmetric frontR, 15 distinct mouths, headphones, and 36 reactions
    assert len(skin["eyes"]["frames"]) == 17
    assert len(skin["sprites"]["mouth"]["frames"]) == 15
    assert "on" in skin["sprites"]["headphones"]["frames"]
    assert len(skin["motion"]["reactions"]) == 36
    assert len(skin["motion"]["idleGestures"]) >= 6

    # Verify Pico-8 Trading Card PNG & raw `tEXt` "pixelpal-skin" round-trip!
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


def test_1_full_body_human_chibi() -> None:
    print("[Test 1] Full-body standing human (1:7 ratio, noisy 2-tone bg) -> chibi normalization...")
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
    assert res["mode"] == "full", f"Expected auto-mode 'full', got {res['mode']!r}"
    skin = res["skin"]
    assert_common_skin_contracts(skin, out_card, "chibi-alex")

    # Verify chibi re-proportioning: anchor & eyeOffset sit in the upper ~45-55% of the sprite
    # (in a raw 1:7 photo without chibi normalization, eyes would sit at ~7% from top!)
    fb = skin["sprites"]["faceBase"]
    rows = fb["frames"]["base"]
    non_empty_ys = [y for y, r in enumerate(rows) if any(ch != "." for ch in r)]
    top_y, bot_y = non_empty_ys[0], non_empty_ys[-1]
    total_h = bot_y - top_y + 1
    eye_y_in_sprite = fb["anchor"][1] + skin["layout"]["eyeOffset"][1]
    eye_rel_frac = (eye_y_in_sprite - top_y) / total_h
    assert 0.22 <= eye_rel_frac <= 0.42, (
        f"Expected chibi eye position around 22%..42% from head top (50% head), got {eye_rel_frac:.2%}"
    )

    # Verify head/face skin tone survived foreground segmentation (warm peach, NOT teal jacket!)
    fr, fg_c, fb_c = p2s.hex_to_rgb(skin["colors"]["face"])
    assert fr > fb_c + 30 and fr > 170, f"Expected warm peach face color, got {skin['colors']['face']} ({fr},{fg_c},{fb_c})"

    # Verify vivid red sneakers were preserved by high-chroma minority accent reservation
    fb_keys = fb["keys"]
    red_chars = [
        ch for ch, cname in fb_keys.items()
        if cname in skin["colors"]
        and (lambda r, g, b: r >= 145 and r - g >= 55 and r - b >= 55)(*p2s.hex_to_rgb(skin["colors"][cname]))
    ]
    assert red_chars, f"Expected vivid red sneaker color preserved in faceBase palette: {skin['colors']}"
    bottom_shoe_rows = rows[max(0, bot_y - 8) : bot_y + 1]
    assert any(ch in row for row in bottom_shoe_rows for ch in red_chars), (
        "Expected red sneaker pixels painted on bottom foot rows of faceBase"
    )

    # Verify zero stray teal jacket pixels bled onto the cheek/head zone
    teal_chars = [
        ch for ch, cname in fb_keys.items()
        if cname in skin["colors"]
        and (lambda r, g, b: g >= 80 and b >= 85 and g > r + 35)(*p2s.hex_to_rgb(skin["colors"][cname]))
    ]
    head_rows = rows[top_y : top_y + int(total_h * 0.44)]
    assert not any(ch in row for row in head_rows for ch in teal_chars), (
        "Found stray teal jacket pixel bleeding into head/cheek rows!"
    )

    # Verify Animation::draw_body rigid zone covers eyes & mouth!
    ay = fb["anchor"][1]
    fh = len(rows)
    rigid_bottom = ay + 0.36 * (fh - ay)
    mouth_y_in_sprite = ay + skin["layout"]["mouthOffset"][1]
    assert mouth_y_in_sprite <= rigid_bottom + 4, (
        f"Mouth y={mouth_y_in_sprite} should stay inside rigid head zone <= {rigid_bottom:.1f}"
    )
    print(f"  PASS: mode={res['mode']}, size={len(rows[0])}x{len(rows)}, eye_rel={eye_rel_frac:.1%}, colors={len(skin['colors'])}")


def test_2_portrait_torso_synthesis() -> None:
    print("[Test 2] Close-up portrait photo -> auto portrait + chibi torso/feet synthesis...")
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
    assert res["mode"] == "portrait", f"Expected auto-mode 'portrait', got {res['mode']!r}"
    skin = res["skin"]
    assert_common_skin_contracts(skin, out_card, "maya-portrait")

    # Verify synthesized lower body/feet exist well below mouth
    fb = skin["sprites"]["faceBase"]
    rows = fb["frames"]["base"]
    non_empty_ys = [y for y, r in enumerate(rows) if any(ch != "." for ch in r)]
    bot_y = non_empty_ys[-1]
    mouth_y = fb["anchor"][1] + skin["layout"]["mouthOffset"][1]
    assert bot_y - mouth_y >= 24, f"Expected synthesized torso+feet below mouth, got {bot_y - mouth_y} px"
    print(f"  PASS: mode={res['mode']}, size={len(rows[0])}x{len(rows)}, below_mouth={bot_y - mouth_y}px, colors={len(skin['colors'])}")


def test_3_pet_with_smoke_prop_cli() -> None:
    print("[Test 3] Pet/animal photo + --smoke-prop via CLI subprocess...")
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
    assert proc.returncode == 0, f"CLI failed (rc={proc.returncode}):\nSTDOUT:\n{proc.stdout}\nSTDERR:\n{proc.stderr}"

    skin = json.loads(out_json.read_text(encoding="utf-8"))
    assert_common_skin_contracts(skin, out_card, "cool-tabby")

    # Verify auto-pet mode + --smoke-prop parts & sprites!
    part_names = [p["sprite"] for p in skin["motion"]["parts"]]
    assert "tail" in part_names, f"Expected pet mode 'tail' part, got {part_names} (stdout={proc.stdout.strip()})"
    assert skin["motion"]["style"] == "bouncy", f"Expected pet style 'bouncy', got {skin['motion']['style']}"
    for req in ("cig", "ember", "smoke0", "smoke1", "smoke2"):
        assert req in part_names, f"Missing smoke part '{req}' in motion.parts: {part_names}"
        assert req in skin["sprites"], f"Missing smoke sprite '{req}' in sprites"
    assert len(skin["motion"]["parts"]) <= 16
    print(f"  PASS: CLI ok, parts={part_names}, colors={len(skin['colors'])}")


def test_4_transparent_alpha_and_bbox() -> None:
    print("[Test 4] Transparent RGBA PNG passthrough & --bbox support...")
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
    print(f"  PASS: mode={res['mode']}, style={skin['motion']['style']}, colors={len(skin['colors'])}")


def main() -> int:
    SCRATCH_DIR.mkdir(parents=True, exist_ok=True)
    test_1_full_body_human_chibi()
    test_2_portrait_torso_synthesis()
    test_3_pet_with_smoke_prop_cli()
    test_4_transparent_alpha_and_bbox()
    print("\nALL 4 PHOTO-TO-SKIN TESTS PASSED (0 errors, 0 warnings)!")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
