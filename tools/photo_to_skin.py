#!/usr/bin/env python3
"""
Pixel Pal — Standalone Photo-to-Character Skin Generator (companion-skin/1).

Converts any photo (full-body human, half-body, portrait, pet, or object) into a
100% valid, animated Pixel Pal character skin JSON AND a Pico-8 style PNG Skin
Trading Card with the complete JSON embedded in a PNG `tEXt` chunk ("pixelpal-skin").

Works 100% out-of-the-box with pure Pillow + numpy (optional `rembg` auto-support).
"""

from __future__ import annotations

import argparse
import json
import math
import os
import re
import shutil
import sys
from collections import Counter, deque
from pathlib import Path
from typing import Any, Dict, List, Optional, Sequence, Tuple

import numpy as np
from PIL import Image, ImageDraw, ImageFont, ImageOps, PngImagePlugin

# ============================================================================
# 1. Pixel Pal Schema Constants (exact match to src/skins.rs & src/motion.rs)
# ============================================================================

STAGE_W = 180
STAGE_H = 158
STAGE_CX = STAGE_W // 2
STAGE_CY = STAGE_H // 2 + 4

STYLES: Tuple[str, ...] = (
    "organic",
    "mechanical",
    "elastic",
    "floating",
    "tentacled",
    "bouncy",
    "rigid",
)

TRAITS: Tuple[str, ...] = (
    "playful",
    "curious",
    "shy",
    "calm",
    "energetic",
    "grumpy",
    "sleepy",
)

MOVES: Tuple[str, ...] = (
    "float",
    "stretch",
    "fade",
    "peek",
    "lean",
    "wave",
    "glow",
    "squash",
    "spring",
    "trail",
    "dance",
    "step",
    "scratch",
    "reach",
    "hug",
    "scan",
    "blinkLight",
    "equalizer",
    "reboot",
    "shake",
    "curl",
    "spin",
    "pulse",
    "freeze",
    "heart",
    "spark",
    "heat",
    "yawn",
    "sway",
    "hover",
    "bow",
    "tuck",
    "sweat",
    "knot",
    "tiptoe",
    "salute",
    "flutter",
    "listen",
    "bounce",
    "dim",
    "creep",
    "fold",
    "point",
    "ripple",
    "nod",
    "wobble",
    "rise",
    "sink",
    "flicker",
)

EVENTS_ALL: Tuple[str, ...] = (
    "idle",
    "typing",
    "music",
    "petting",
    "drag",
    "throw",
    "landing",
    "cpu",
    "video",
    "call",
    "inactive",
    "return",
    "achievement",
    "reminder",
    "gaming",
    "reading",
    "coding",
    "switch",
    "notification",
    "files",
    "clean",
    "edge",
    "joy",
    "surprise",
    "sleep",
    "wake",
    "walk",
    "coffee",
    "butterfly",
    "juggle",
    "hello",
    "nap",
    "fish",
    "draw",
    "plane",
    "celebrate",
    "rare",
)

REACTION_EVENTS: Tuple[str, ...] = tuple(e for e in EVENTS_ALL if e != "idle")

EYE_FRAMES_17: Tuple[str, ...] = (
    "open",
    "wide",
    "half",
    "angry",
    "sad",
    "bored",
    "think",
    "focus",
    "suspicious",
    "lid30",
    "shut",
    "happy",
    "heart",
    "star",
    "glitch",
    "spiral",
    "sleepy",
)

EYE_OPEN_FRAMES: Tuple[str, ...] = (
    "open",
    "wide",
    "half",
    "angry",
    "sad",
    "bored",
    "think",
    "focus",
    "suspicious",
    "lid30",
)

MOUTH_FRAMES_15: Tuple[str, ...] = (
    "neutral",
    "happy",
    "grin",
    "o",
    "frown",
    "sad",
    "flat",
    "hmm",
    "whistle",
    "dizzy",
    "yawn",
    "asleep",
    "talkA",
    "talkB",
    "small",
)

REQUIRED_BODY_POSES: Tuple[str, ...] = (
    "base",
    "idle2",
    "bounce",
    "happy",
    "sleep",
    "angry",
)

HEX6_RE = re.compile(r"^#[0-9a-fA-F]{6}$")

# Built-in crisp 5x7 pixel font for retro Pico-8 card rendering
PIXEL_FONT_5X7: Dict[str, Tuple[str, ...]] = {
    "A": ("01110", "10001", "10001", "11111", "10001", "10001", "10001"),
    "B": ("11110", "10001", "10001", "11110", "10001", "10001", "11110"),
    "C": ("01110", "10001", "10000", "10000", "10000", "10001", "01110"),
    "D": ("11110", "10001", "10001", "10001", "10001", "10001", "11110"),
    "E": ("11111", "10000", "10000", "11110", "10000", "10000", "11111"),
    "F": ("11111", "10000", "10000", "11110", "10000", "10000", "10000"),
    "G": ("01110", "10001", "10000", "10111", "10001", "10001", "01110"),
    "H": ("10001", "10001", "10001", "11111", "10001", "10001", "10001"),
    "I": ("01110", "00100", "00100", "00100", "00100", "00100", "01110"),
    "J": ("00111", "00010", "00010", "00010", "10010", "10010", "01100"),
    "K": ("10001", "10010", "10100", "11000", "10100", "10010", "10001"),
    "L": ("10000", "10000", "10000", "10000", "10000", "10000", "11111"),
    "M": ("10001", "11011", "10101", "10101", "10001", "10001", "10001"),
    "N": ("10001", "11001", "10101", "10011", "10001", "10001", "10001"),
    "O": ("01110", "10001", "10001", "10001", "10001", "10001", "01110"),
    "P": ("11110", "10001", "10001", "11110", "10000", "10000", "10000"),
    "Q": ("01110", "10001", "10001", "10001", "10101", "10010", "01101"),
    "R": ("11110", "10001", "10001", "11110", "10100", "10010", "10001"),
    "S": ("01111", "10000", "10000", "01110", "00001", "00001", "11110"),
    "T": ("11111", "00100", "00100", "00100", "00100", "00100", "00100"),
    "U": ("10001", "10001", "10001", "10001", "10001", "10001", "01110"),
    "V": ("10001", "10001", "10001", "10001", "10001", "01010", "00100"),
    "W": ("10001", "10001", "10001", "10101", "10101", "11011", "10001"),
    "X": ("10001", "10001", "01010", "00100", "01010", "10001", "10001"),
    "Y": ("10001", "10001", "01010", "00100", "00100", "00100", "00100"),
    "Z": ("11111", "00001", "00010", "00100", "01000", "10000", "11111"),
    "0": ("01110", "10011", "10101", "10101", "11001", "10001", "01110"),
    "1": ("00100", "01100", "00100", "00100", "00100", "00100", "01110"),
    "2": ("01110", "10001", "00001", "00110", "01000", "10000", "11111"),
    "3": ("11110", "00001", "00001", "01110", "00001", "00001", "11110"),
    "4": ("00010", "00110", "01010", "10010", "11111", "00010", "00010"),
    "5": ("11111", "10000", "11110", "00001", "00001", "10001", "01110"),
    "6": ("01110", "10000", "10000", "11110", "10001", "10001", "01110"),
    "7": ("11111", "00001", "00010", "00100", "01000", "01000", "01000"),
    "8": ("01110", "10001", "10001", "01110", "10001", "10001", "01110"),
    "9": ("01110", "10001", "10001", "01111", "00001", "00001", "01110"),
    " ": ("00000", "00000", "00000", "00000", "00000", "00000", "00000"),
    "-": ("00000", "00000", "00000", "11111", "00000", "00000", "00000"),
    "—": ("00000", "00000", "00000", "11111", "00000", "00000", "00000"),
    "_": ("00000", "00000", "00000", "00000", "00000", "00000", "11111"),
    ".": ("00000", "00000", "00000", "00000", "00000", "01100", "01100"),
    ",": ("00000", "00000", "00000", "00000", "00110", "00100", "01000"),
    ":": ("00000", "00100", "00100", "00000", "00100", "00100", "00000"),
    "/": ("00001", "00010", "00010", "00100", "01000", "01000", "10000"),
    "!": ("00100", "00100", "00100", "00100", "00100", "00000", "00100"),
    "?": ("01110", "10001", "00001", "00110", "00100", "00000", "00100"),
    "#": ("01010", "11111", "01010", "01010", "11111", "01010", "00000"),
    "@": ("01110", "10001", "10111", "10101", "10110", "10000", "01110"),
    "+": ("00000", "00100", "00100", "11111", "00100", "00100", "00000"),
    "(": ("00010", "00100", "01000", "01000", "01000", "00100", "00010"),
    ")": ("01000", "00100", "00010", "00010", "00010", "00100", "01000"),
    "'": ("00100", "00100", "00000", "00000", "00000", "00000", "00000"),
}


# ============================================================================
# 2. Perceptual Color Space Math (OKLab, YCbCr, K-Means++)
# ============================================================================


def srgb_to_linear(c: np.ndarray) -> np.ndarray:
    c = np.clip(c, 0.0, 1.0)
    return np.where(c <= 0.04045, c / 12.92, np.power((c + 0.055) / 1.055, 2.4))


def linear_to_srgb(c: np.ndarray) -> np.ndarray:
    c = np.clip(c, 0.0, 1.0)
    return np.where(c <= 0.0031308, 12.92 * c, 1.055 * np.power(c, 1.0 / 2.4) - 0.055)


def rgb_to_oklab(rgb: np.ndarray) -> np.ndarray:
    """Convert float/uint8 RGB (..., 3) in [0..255] to OKLab (..., 3)."""
    arr = np.asarray(rgb, dtype=np.float32) / 255.0
    lin = srgb_to_linear(arr)
    r, g, b = lin[..., 0], lin[..., 1], lin[..., 2]

    l = 0.4122214708 * r + 0.5363325363 * g + 0.0514459929 * b
    m = 0.2119034982 * r + 0.6806995451 * g + 0.1073969566 * b
    s = 0.0883024619 * r + 0.2817188376 * g + 0.6299787005 * b

    l_ = np.cbrt(np.maximum(l, 0.0))
    m_ = np.cbrt(np.maximum(m, 0.0))
    s_ = np.cbrt(np.maximum(s, 0.0))

    L = 0.2104542553 * l_ + 0.7936177850 * m_ - 0.0040720468 * s_
    a = 1.9779984951 * l_ - 2.4285922050 * m_ + 0.4505937099 * s_
    b_ = 0.0259040371 * l_ + 0.7827717662 * m_ - 0.8086757660 * s_
    return np.stack([L, a, b_], axis=-1)


def oklab_to_rgb(lab: np.ndarray) -> np.ndarray:
    """Convert OKLab (..., 3) back to uint8 RGB (..., 3)."""
    lab = np.asarray(lab, dtype=np.float32)
    L, a, b = lab[..., 0], lab[..., 1], lab[..., 2]

    l_ = L + 0.3963377774 * a + 0.2158037573 * b
    m_ = L - 0.1055613458 * a - 0.0638541728 * b
    s_ = L - 0.0894841775 * a - 1.2914855480 * b

    l = l_ * l_ * l_
    m = m_ * m_ * m_
    s = s_ * s_ * s_

    r = +4.0767416621 * l - 3.3077115913 * m + 0.2309699292 * s
    g = -1.2684380046 * l + 2.6097574011 * m - 0.3413193965 * s
    b_ = -0.0041960863 * l - 0.7034186147 * m + 1.7076147010 * s

    lin = np.stack([r, g, b_], axis=-1)
    srgb = linear_to_srgb(lin)
    return np.clip(np.round(srgb * 255.0), 0, 255).astype(np.uint8)


def rgb_to_hex(rgb: Sequence[int]) -> str:
    return "#{:02x}{:02x}{:02x}".format(
        int(np.clip(rgb[0], 0, 255)),
        int(np.clip(rgb[1], 0, 255)),
        int(np.clip(rgb[2], 0, 255)),
    )


def hex_to_rgb(h: str) -> Tuple[int, int, int]:
    h = h.lstrip("#")
    return (int(h[0:2], 16), int(h[2:4], 16), int(h[4:6], 16))


def shift_oklab_lightness(rgb: Sequence[int], delta_l: float, chroma_scale: float = 1.0) -> Tuple[int, int, int]:
    lab = rgb_to_oklab(np.array(rgb, dtype=np.float32))
    lab[0] = float(np.clip(lab[0] + delta_l, 0.08, 0.96))
    lab[1] *= chroma_scale
    lab[2] *= chroma_scale
    out = oklab_to_rgb(lab)
    return (int(out[0]), int(out[1]), int(out[2]))


def make_ink_color(base_rgb: Sequence[int]) -> Tuple[int, int, int]:
    """Create a rich dark tinted ink outline color derived from the subject."""
    lab = rgb_to_oklab(np.array(base_rgb, dtype=np.float32))
    lab[0] = 0.17
    lab[1] = float(np.clip(lab[1] * 0.35, -0.03, 0.03))
    lab[2] = float(np.clip(lab[2] * 0.35, -0.03, 0.03))
    out = oklab_to_rgb(lab)
    return (int(out[0]), int(out[1]), int(out[2]))


def kmeans_pp(
    points: np.ndarray,
    k: int,
    max_iter: int = 18,
    seed: int = 42,
) -> Tuple[np.ndarray, np.ndarray]:
    """Deterministic pure-numpy k-means++ in OKLab space."""
    n = len(points)
    if n == 0:
        return np.zeros((1, points.shape[1]), dtype=np.float32), np.zeros(0, dtype=np.int32)
    k = max(1, min(k, n))
    rng = np.random.default_rng(seed)

    # K-means++ deterministic-seeded initialization
    centers = np.empty((k, points.shape[1]), dtype=np.float32)
    first_idx = int(np.argmin(np.sum((points - np.mean(points, axis=0)) ** 2, axis=1)))
    centers[0] = points[first_idx]
    min_dist_sq = np.sum((points - centers[0]) ** 2, axis=1)

    for c_idx in range(1, k):
        total = float(np.sum(min_dist_sq))
        if total <= 1e-12:
            centers[c_idx] = points[c_idx % n]
            continue
        probs = min_dist_sq / total
        nxt = int(rng.choice(n, p=probs))
        centers[c_idx] = points[nxt]
        d2 = np.sum((points - centers[c_idx]) ** 2, axis=1)
        min_dist_sq = np.minimum(min_dist_sq, d2)

    labels = np.zeros(n, dtype=np.int32)
    for _ in range(max_iter):
        # Compute squared distances (n, k)
        diff = points[:, None, :] - centers[None, :, :]
        dist_sq = np.sum(diff * diff, axis=2)
        new_labels = np.argmin(dist_sq, axis=1).astype(np.int32)
        if np.array_equal(new_labels, labels):
            break
        labels = new_labels
        for j in range(k):
            mask_j = labels == j
            if np.any(mask_j):
                centers[j] = np.mean(points[mask_j], axis=0)
    return centers, labels


# ============================================================================
# 3. Stage 1 — Robust Multi-Cue Foreground Segmentation (Pure numpy + Pillow)
# ============================================================================


def morph_erode(mask: np.ndarray, radius: int = 1) -> np.ndarray:
    h, w = mask.shape
    out = mask.copy()
    for _ in range(radius):
        padded = np.pad(out, 1, mode="constant", constant_values=False)
        out = (
            padded[1:-1, 1:-1]
            & padded[:-2, 1:-1]
            & padded[2:, 1:-1]
            & padded[1:-1, :-2]
            & padded[1:-1, 2:]
        )
    return out


def morph_dilate(mask: np.ndarray, radius: int = 1) -> np.ndarray:
    out = mask.copy()
    for _ in range(radius):
        padded = np.pad(out, 1, mode="constant", constant_values=False)
        out = (
            padded[1:-1, 1:-1]
            | padded[:-2, 1:-1]
            | padded[2:, 1:-1]
            | padded[1:-1, :-2]
            | padded[1:-1, 2:]
        )
    return out


def morph_open(mask: np.ndarray, radius: int = 1) -> np.ndarray:
    return morph_dilate(morph_erode(mask, radius), radius)


def morph_close(mask: np.ndarray, radius: int = 1) -> np.ndarray:
    return morph_erode(morph_dilate(mask, radius), radius)


def fill_holes(mask: np.ndarray) -> np.ndarray:
    """Fill all interior holes of a binary mask via exterior BFS flood-fill."""
    h, w = mask.shape
    visited = np.zeros((h, w), dtype=bool)
    q: deque[Tuple[int, int]] = deque()
    for x in range(w):
        if not mask[0, x]:
            visited[0, x] = True
            q.append((0, x))
        if not mask[h - 1, x]:
            visited[h - 1, x] = True
            q.append((h - 1, x))
    for y in range(1, h - 1):
        if not mask[y, 0]:
            visited[y, 0] = True
            q.append((y, 0))
        if not mask[y, w - 1]:
            visited[y, w - 1] = True
            q.append((y, w - 1))

    while q:
        cy, cx = q.popleft()
        if cy > 0 and not mask[cy - 1, cx] and not visited[cy - 1, cx]:
            visited[cy - 1, cx] = True
            q.append((cy - 1, cx))
        if cy + 1 < h and not mask[cy + 1, cx] and not visited[cy + 1, cx]:
            visited[cy + 1, cx] = True
            q.append((cy + 1, cx))
        if cx > 0 and not mask[cy, cx - 1] and not visited[cy, cx - 1]:
            visited[cy, cx - 1] = True
            q.append((cy, cx - 1))
        if cx + 1 < w and not mask[cy, cx + 1] and not visited[cy, cx + 1]:
            visited[cy, cx + 1] = True
            q.append((cy, cx + 1))

    return ~visited


def largest_connected_component(mask: np.ndarray) -> np.ndarray:
    """Extract the largest 4-connected foreground component (preferring central components)."""
    h, w = mask.shape
    visited = np.zeros((h, w), dtype=bool)
    best_pixels: List[Tuple[int, int]] = []
    best_score = -1.0

    ys, xs = np.nonzero(mask)
    if len(ys) == 0:
        return mask

    cx_img, cy_img = w * 0.5, h * 0.5
    for sy, sx in zip(ys.tolist(), xs.tolist()):
        if visited[sy, sx]:
            continue
        comp: List[Tuple[int, int]] = []
        q: deque[Tuple[int, int]] = deque([(sy, sx)])
        visited[sy, sx] = True
        sum_x = 0.0
        sum_y = 0.0
        while q:
            y, x = q.popleft()
            comp.append((y, x))
            sum_x += x
            sum_y += y
            if y > 0 and mask[y - 1, x] and not visited[y - 1, x]:
                visited[y - 1, x] = True
                q.append((y - 1, x))
            if y + 1 < h and mask[y + 1, x] and not visited[y + 1, x]:
                visited[y + 1, x] = True
                q.append((y + 1, x))
            if x > 0 and mask[y, x - 1] and not visited[y, x - 1]:
                visited[y, x - 1] = True
                q.append((y, x - 1))
            if x + 1 < w and mask[y, x + 1] and not visited[y, x + 1]:
                visited[y, x + 1] = True
                q.append((y, x + 1))

        area = len(comp)
        mean_x = sum_x / area
        mean_y = sum_y / area
        # Slight center preference so a large central subject beats a noisy corner patch
        dist_center = math.hypot((mean_x - cx_img) / max(w, 1), (mean_y - cy_img) / max(h, 1))
        score = area * (1.15 - 0.35 * min(dist_center, 1.0))
        if score > best_score:
            best_score = score
            best_pixels = comp

    out = np.zeros((h, w), dtype=bool)
    if best_pixels:
        py = np.fromiter((p[0] for p in best_pixels), dtype=np.int32)
        px = np.fromiter((p[1] for p in best_pixels), dtype=np.int32)
        out[py, px] = True
    return out


def sobel_edge_magnitude(lab: np.ndarray) -> np.ndarray:
    """Compute perceptual Sobel gradient magnitude on OKLab image (H, W, 3)."""
    p = np.pad(lab, ((1, 1), (1, 1), (0, 0)), mode="edge")
    gx = (
        -p[:-2, :-2] + p[:-2, 2:]
        - 2.0 * p[1:-1, :-2] + 2.0 * p[1:-1, 2:]
        - p[2:, :-2] + p[2:, 2:]
    )
    gy = (
        -p[:-2, :-2] - 2.0 * p[:-2, 1:-1] - p[:-2, 2:]
        + p[2:, :-2] + 2.0 * p[2:, 1:-1] + p[2:, 2:]
    )
    # Weight L slightly lower relative to chromaticity to catch isoluminant edges
    weights = np.array([1.0, 2.2, 2.2], dtype=np.float32)
    mag = np.sqrt(np.sum((gx * gx + gy * gy) * weights[None, None, :], axis=-1))
    return mag / 4.0


def load_image_rgba(path: Path, bbox: Optional[Tuple[int, int, int, int]] = None) -> Image.Image:
    img = Image.open(path)
    img = ImageOps.exif_transpose(img).convert("RGBA")
    if bbox is not None:
        x, y, w, h = bbox
        x0 = max(0, x)
        y0 = max(0, y)
        x1 = min(img.width, x + w)
        y1 = min(img.height, y + h)
        if x1 > x0 and y1 > y0:
            img = img.crop((x0, y0, x1, y1))
    return img


def segment_foreground(
    img: Image.Image,
    bg_tol: float = 1.0,
    use_rembg: str = "auto",
) -> Tuple[np.ndarray, np.ndarray]:
    """
    Returns (rgba_work, fg_mask) at a clean working resolution (max side <= 256 px).
    - Respects existing alpha transparency (>= 5% border pixels with alpha < 240).
    - Optionally uses `rembg` when `use_rembg == "auto"` and installed.
    - Otherwise runs multi-cue pure-numpy OKLab border k-means + Sobel barrier +
      corner-seeded flood-fill + center prior + morphology + hole filling + LCC.
    """
    # Scale to working size (max 256 px) while preserving aspect ratio
    max_side = 256
    w0, h0 = img.size
    scale = min(1.0, max_side / max(w0, h0))
    work_w = max(24, int(round(w0 * scale)))
    work_h = max(24, int(round(h0 * scale)))
    work_img = img.resize((work_w, work_h), Image.Resampling.LANCZOS) if scale < 1.0 else img.copy()
    rgba = np.array(work_img, dtype=np.uint8)
    alpha = rgba[..., 3]

    # Check if input already has meaningful transparency on border
    border_mask = np.zeros((work_h, work_w), dtype=bool)
    bw = max(1, min(3, min(work_w, work_h) // 20))
    border_mask[:bw, :] = True
    border_mask[-bw:, :] = True
    border_mask[:, :bw] = True
    border_mask[:, -bw:] = True
    border_alpha = alpha[border_mask]
    if float(np.mean(border_alpha < 240)) >= 0.05:
        fg = alpha >= 128
        fg_frac = float(np.mean(fg))
        if 0.02 <= fg_frac <= 0.96:
            fg = largest_connected_component(fill_holes(fg))
            return rgba, fg

    # Optional rembg if installed and allowed
    if use_rembg == "auto":
        try:
            import rembg  # type: ignore

            removed = rembg.remove(work_img).convert("RGBA")
            r_arr = np.array(removed, dtype=np.uint8)
            fg = r_arr[..., 3] >= 128
            if 0.02 <= float(np.mean(fg)) <= 0.96:
                fg = largest_connected_component(fill_holes(morph_close(fg, 1)))
                return r_arr, fg
        except Exception:
            pass

    # Pure-numpy multi-cue foreground segmentation
    rgb = rgba[..., :3]
    lab = rgb_to_oklab(rgb)
    edges = sobel_edge_magnitude(lab)

    # Sample border strips: top, left, right, and outer bottom corners (avoiding bottom-center feet!)
    strip_y = max(2, int(work_h * 0.06))
    strip_x = max(2, int(work_w * 0.06))
    corner_x = max(3, int(work_w * 0.18))

    sample_mask = np.zeros((work_h, work_w), dtype=bool)
    sample_mask[:strip_y, :] = True
    sample_mask[:, :strip_x] = True
    sample_mask[:, -strip_x:] = True
    sample_mask[-strip_y:, :corner_x] = True
    sample_mask[-strip_y:, -corner_x:] = True

    # Augment OKLab with gentle vertical spatial coordinate so a warm floor at the bottom
    # cannot falsely match a warm face at the top of the frame (solves wall+floor backgrounds!).
    yy_norm = np.linspace(0.0, 1.0, work_h, dtype=np.float32)[:, None]
    y_feat = np.broadcast_to(yy_norm * 0.24, (work_h, work_w))[..., None]
    feat = np.concatenate([lab, y_feat], axis=-1)  # (H, W, 4)

    border_feat = feat[sample_mask]
    if len(border_feat) > 4000:
        step = len(border_feat) // 4000
        border_feat = border_feat[::step]

    # Multi-modal k-means++ on spatially-aware border pixels
    k_bg = min(5, max(1, len(border_feat) // 25))
    centers, labels = kmeans_pp(border_feat, k=k_bg, max_iter=16, seed=7)

    # Compute per-cluster diagonal std (with perceptual floor)
    stds = np.full_like(centers, 0.045)
    min_std = np.array([0.035, 0.022, 0.022, 0.08], dtype=np.float32)
    fallback_std = np.array([0.055, 0.035, 0.035, 0.10], dtype=np.float32)
    for j in range(len(centers)):
        pts = border_feat[labels == j]
        if len(pts) >= 5:
            stds[j] = np.maximum(np.std(pts, axis=0), min_std)
        else:
            stds[j] = fallback_std

    # Per-pixel Euclidean & diagonal Mahalanobis distance to nearest spatially-aware bg cluster
    flat_feat = feat.reshape(-1, 4)
    diff = flat_feat[:, None, :] - centers[None, :, :]  # (N, K, 4)
    d_euc = np.sqrt(np.sum(diff * diff, axis=2))  # (N, K)
    norm_diff = diff / stds[None, :, :]
    d_mah = np.sqrt(np.sum(norm_diff * norm_diff, axis=2) / 4.0)  # (N, K)
    d_combined = np.min(0.65 * d_euc + 0.35 * (d_mah * 0.055), axis=1).reshape(work_h, work_w)

    # Adaptive threshold from 92nd percentile of border self-distance
    border_d = d_combined[sample_mask]
    base_thresh = max(0.085, float(np.percentile(border_d, 92)) * 1.45)
    thresh = base_thresh * float(np.clip(bg_tol, 0.35, 3.0))

    # Edge barrier threshold (80th percentile of nonzero edges, bounded)
    edge_thresh = max(0.09, min(0.28, float(np.percentile(edges, 85)) * 1.15))

    # Corner/border-seeded flood-fill for exterior background
    bg_flood = np.zeros((work_h, work_w), dtype=bool)
    q: deque[Tuple[int, int]] = deque()

    def try_seed(y: int, x: int) -> None:
        if not bg_flood[y, x] and d_combined[y, x] <= thresh * 1.25:
            bg_flood[y, x] = True
            q.append((y, x))

    for x in range(work_w):
        try_seed(0, x)
        if x < corner_x or x >= work_w - corner_x:
            try_seed(work_h - 1, x)
    for y in range(work_h):
        try_seed(y, 0)
        try_seed(y, work_w - 1)

    while q:
        cy, cx = q.popleft()
        cur_lab = lab[cy, cx]
        for ny, nx in ((cy - 1, cx), (cy + 1, cx), (cy, cx - 1), (cy, cx + 1)):
            if 0 <= ny < work_h and 0 <= nx < work_w and not bg_flood[ny, nx]:
                d_val = d_combined[ny, nx]
                if d_val <= thresh:
                    # Respect strong edge barriers unless pixel is clearly background color
                    step_diff = float(np.linalg.norm(lab[ny, nx] - cur_lab))
                    if d_val <= thresh * 0.65 or (edges[ny, nx] < edge_thresh and step_diff < thresh * 1.3):
                        bg_flood[ny, nx] = True
                        q.append((ny, nx))

    # Combine flood-fill mask with center/vertical subject prior
    yy, xx = np.mgrid[0:work_h, 0:work_w]
    nx_norm = (xx - work_w * 0.5) / max(work_w * 0.45, 1.0)
    ny_norm = (yy - work_h * 0.52) / max(work_h * 0.48, 1.0)
    prior = np.exp(-0.5 * (nx_norm * nx_norm * 1.2 + ny_norm * ny_norm * 0.85))

    # Foreground is everything not flooded as background, refined by distance+prior
    fg = ~bg_flood
    # Also strip obvious interior background pockets ONLY if they are far from center and match bg tightly
    outer_bg = (d_combined < thresh * 0.55) & (prior < 0.25)
    fg = fg & ~outer_bg

    # Morphological cleanup + hole filling + largest connected component
    fg = morph_open(fg, radius=1)
    fg = morph_close(fg, radius=2)
    fg = fill_holes(fg)
    fg = largest_connected_component(fg)

    # Safety check if mask collapsed or ate whole image
    fg_frac = float(np.mean(fg))
    if fg_frac < 0.03 or fg_frac > 0.96:
        # Fallback: pure distance threshold with gentle center bias
        score = d_combined + 0.04 * prior
        alt_t = float(np.percentile(score, 55))
        fg = score >= alt_t
        fg = largest_connected_component(fill_holes(morph_close(morph_open(fg, 1), 2)))
        if float(np.mean(fg)) < 0.03:
            # Ultimate fallback: central oval
            fg = (nx_norm * nx_norm + ny_norm * ny_norm) <= 0.72

    return rgba, fg


# ============================================================================
# 4. Stage 2 — Framing Detection & Chibi Anatomical Normalization
# ============================================================================


def detect_skin_mask(rgb: np.ndarray, fg: np.ndarray) -> np.ndarray:
    """Detect human skin tones across light, medium, and dark complexions while rejecting vivid orange/yellow fur."""
    r = rgb[..., 0].astype(np.float32)
    g = rgb[..., 1].astype(np.float32)
    b = rgb[..., 2].astype(np.float32)

    y_ch = 0.299 * r + 0.587 * g + 0.114 * b
    cb = 128.0 - 0.168736 * r - 0.331264 * g + 0.5 * b
    cr = 128.0 + 0.5 * r - 0.418688 * g - 0.081312 * b
    ycbcr_skin = (y_ch > 42.0) & (cb >= 84.0) & (cb <= 126.0) & (cr >= 133.0) & (cr <= 168.0)

    lab = rgb_to_oklab(rgb)
    L, a, b_ = lab[..., 0], lab[..., 1], lab[..., 2]
    chroma = np.hypot(a, b_)
    oklab_skin = (
        (L >= 0.30)
        & (L <= 0.94)
        & (a >= 0.018)
        & (a <= 0.105)
        & (b_ >= 0.015)
        & (b_ <= 0.105)
        & (chroma <= 0.125)
        & (b_ <= a * 1.75 + 0.025)
    )
    # Require natural warm skin ordering (rejects vivid saturated orange fur where r-b > 135)
    warm_rgb = (r >= g - 4.0) & (r > b + 8.0) & ((r - b) <= 132.0)
    return fg & warm_rgb & ycbcr_skin & oklab_skin


def smooth_1d(arr: np.ndarray, win: int = 5) -> np.ndarray:
    if len(arr) < win or win <= 1:
        return arr.copy()
    kernel = np.ones(win, dtype=np.float32) / win
    padded = np.pad(arr.astype(np.float32), win // 2, mode="edge")
    return np.convolve(padded, kernel, mode="valid")[: len(arr)]


def crop_to_mask(rgba: np.ndarray, fg: np.ndarray) -> Tuple[np.ndarray, np.ndarray]:
    ys, xs = np.nonzero(fg)
    if len(ys) == 0:
        return rgba, fg
    y0, y1 = int(ys.min()), int(ys.max()) + 1
    x0, x1 = int(xs.min()), int(xs.max()) + 1
    return rgba[y0:y1, x0:x1].copy(), fg[y0:y1, x0:x1].copy()


def compute_edt_2d(fg_mask: np.ndarray) -> np.ndarray:
    """
    Exact O(W*H) 2-pass squared Euclidean Distance Transform (Felzenszwalb & Huttenlocher)
    in pure numpy (zero scipy dependency). Returns float32 Euclidean distance to nearest
    exterior/background pixel (0.0 outside fg_mask, >= 1.0 inside fg_mask).
    """
    mask = np.asarray(fg_mask, dtype=bool)
    h, w = mask.shape
    if h == 0 or w == 0:
        return np.zeros((h, w), dtype=np.float32)

    # Pad by 1 pixel of False on all 4 sides so image boundaries act as exterior
    padded = np.pad(mask, 1, mode="constant", constant_values=False)
    ph, pw = padded.shape

    # Pass 1 (along columns): exact 1D distance on binary column -> vectorized across width
    inf_val = float(ph + pw + 10)
    d1 = np.full((ph, pw), inf_val, dtype=np.float32)
    d1[~padded] = 0.0
    for y in range(1, ph):
        d1[y] = np.minimum(d1[y], d1[y - 1] + 1.0)
    for y in range(ph - 2, -1, -1):
        d1[y] = np.minimum(d1[y], d1[y + 1] + 1.0)
    g = d1 * d1  # Exact 1D squared distance along columns

    # Pass 2 (along rows): exact 1D parabola lower envelope
    out_sq = np.zeros((h, w), dtype=np.float32)
    v = [0] * pw
    z = [0.0] * (pw + 1)
    pos_inf = float("inf")
    neg_inf = float("-inf")

    for y in range(1, h + 1):
        row = g[y].tolist()
        k = 0
        v[0] = 0
        z[0] = neg_inf
        z[1] = pos_inf
        for q in range(1, pw):
            fq_q2 = row[q] + q * q
            while True:
                r = v[k]
                s = (fq_q2 - (row[r] + r * r)) / (2.0 * (q - r))
                if s <= z[k]:
                    k -= 1
                else:
                    k += 1
                    v[k] = q
                    z[k] = s
                    z[k + 1] = pos_inf
                    break
        k = 0
        res_row = out_sq[y - 1]
        for q in range(1, w + 1):
            while z[k + 1] < q:
                k += 1
            r = v[k]
            dq = q - r
            res_row[q - 1] = dq * dq + row[r]

    return np.sqrt(np.maximum(out_sq, 0.0)).astype(np.float32)


def _row_contiguous_runs(row_bool: np.ndarray, min_len: int = 1) -> List[Tuple[int, int]]:
    """Return list of (start_x, end_x_inclusive) contiguous True runs in a 1D bool array."""
    if not np.any(row_bool):
        return []
    padded = np.concatenate(([False], row_bool, [False]))
    diff = np.diff(padded.astype(np.int8))
    starts = np.nonzero(diff == 1)[0]
    ends = np.nonzero(diff == -1)[0] - 1
    return [(int(s), int(e)) for s, e in zip(starts.tolist(), ends.tolist()) if (e - s + 1) >= min_len]


def analyze_cranium_and_neck(
    fg_mask: np.ndarray,
    edt: Optional[np.ndarray] = None,
) -> Dict[str, Any]:
    """
    Use exact 2D EDT row-maxima + contiguous horizontal run analysis to find:
      - true solid cranium circle (cranium_cx, cranium_cy, cranium_r)
      - cranium_top_y (skull crown where solid skull narrows/splits into ears or horns)
      - cranium_bot_y / neck_y (local EDT/width minimum between head lobe & lower body lobe)
      - already_chibi guard (prevents stretching tall-eared pets or chibi stickers!)
    """
    h, w = fg_mask.shape
    if edt is None:
        edt = compute_edt_2d(fg_mask)

    ys_fg = np.nonzero(np.any(fg_mask, axis=1))[0]
    top_y = int(ys_fg[0]) if len(ys_fg) > 0 else 0
    bot_y = int(ys_fg[-1]) if len(ys_fg) > 0 else max(0, h - 1)
    bbox_h = max(1, bot_y - top_y + 1)

    edt_row_max = np.max(edt, axis=1)
    edt_row_argmax = np.argmax(edt, axis=1)
    win = max(3, (h // 35) | 1)
    edt_smooth = smooth_1d(edt_row_max, win)

    min_run = max(1, int(round(w * 0.04)))
    num_runs = np.zeros(h, dtype=np.int32)
    max_run_w = np.zeros(h, dtype=np.int32)
    total_span = np.zeros(h, dtype=np.int32)
    row_cx = np.full(h, w // 2, dtype=np.float32)

    for y in range(h):
        runs = _row_contiguous_runs(fg_mask[y], min_len=min_run)
        if not runs:
            runs = _row_contiguous_runs(fg_mask[y], min_len=1)
        num_runs[y] = len(runs)
        if runs:
            max_run_w[y] = max(e - s + 1 for s, e in runs)
            total_span[y] = runs[-1][1] - runs[0][0] + 1
            xs_y = np.nonzero(fg_mask[y])[0]
            row_cx[y] = float(np.mean(xs_y))

    # A row belongs to a solid unsplit skull core when one contiguous run dominates the span
    is_solid_run = (num_runs == 1) | (max_run_w >= 0.62 * np.maximum(total_span, 1))
    global_max_edt = float(np.max(edt_row_max)) if h > 0 else 1.0
    upper_end = min(h, top_y + max(6, int(round(bbox_h * 0.68))))

    # Scan top-to-bottom for the FIRST prominent solid lobe (skips separated ears / thin antennas!)
    min_cranium_edt = max(2.2, 0.28 * global_max_edt)
    cand_peaks: List[int] = []
    for y in range(top_y + 1, max(top_y + 2, upper_end - 1)):
        if not is_solid_run[y]:
            continue
        val = float(edt_smooth[y])
        if val < min_cranium_edt:
            continue
        # Local maximum over a small neighborhood
        nb_lo = max(top_y, y - max(2, win // 2))
        nb_hi = min(upper_end, y + max(2, win // 2) + 1)
        if val >= float(np.max(edt_smooth[nb_lo:nb_hi])) - 1e-4:
            if not cand_peaks or (y - cand_peaks[-1]) > max(3, int(bbox_h * 0.08)):
                cand_peaks.append(y)

    # Filter peaks: pick the topmost solid lobe that either has a real dip below it (neck!)
    # or is near the global upper maximum (single-lobe portrait / compact pet / object).
    upper_solid_vals = edt_smooth[top_y:upper_end] * is_solid_run[top_y:upper_end]
    best_upper_y = top_y + int(np.argmax(upper_solid_vals)) if upper_end > top_y else top_y
    best_upper_val = float(edt_smooth[best_upper_y]) if upper_end > top_y else global_max_edt

    cranium_cy = best_upper_y
    for pk in cand_peaks:
        pk_val = float(edt_smooth[pk])
        # Check if there is a meaningful dip below pk (head-to-neck pinch) within 1.5 * pk_val
        look_lo = min(h - 1, pk + max(2, int(round(pk_val * 0.45))))
        look_hi = min(h, pk + max(4, int(round(pk_val * 1.65))))
        if look_hi > look_lo:
            min_after = float(np.min(edt_smooth[look_lo:look_hi]))
            has_dip = min_after < pk_val * 0.88
        else:
            has_dip = False
        if has_dip or pk_val >= best_upper_val * 0.82:
            cranium_cy = pk
            break

    cranium_r = max(2.0, float(edt_row_max[cranium_cy]))
    cranium_cx = int(edt_row_argmax[cranium_cy])

    # Determine cranium_top_y: walk upward from cranium_cy while midline is solid fg
    # and the central contiguous run hasn't split into ears or narrowed to a thin protrusion.
    cranium_diam = max(4, int(max_run_w[cranium_cy]))
    min_crown_w = max(3, int(round(cranium_diam * 0.42)))
    cranium_top_y = cranium_cy
    for y in range(cranium_cy, top_y - 1, -1):
        if not fg_mask[y, cranium_cx]:
            break
        runs_y = _row_contiguous_runs(fg_mask[y], min_len=1)
        central_w = 0
        for s, e in runs_y:
            if s <= cranium_cx <= e:
                central_w = e - s + 1
                break
        if central_w < min_crown_w:
            break
        # Also stop if the row has split into two wide separated lobes (ear gap!)
        if num_runs[y] >= 2 and central_w < int(round(cranium_diam * 0.55)):
            break
        cranium_top_y = y

    # Clamp cranium_top_y cleanly relative to the inscribed circle top
    circle_top = max(top_y, int(round(cranium_cy - cranium_r * 1.12)))
    cranium_top_y = max(circle_top, cranium_top_y)

    # Check if there is a genuine ear/horn gap above cranium_top_y
    ear_zone_h = max(0, cranium_top_y - top_y)
    has_ear_gap = False
    if ear_zone_h >= max(2, int(round(bbox_h * 0.06))):
        gap_rows = int(np.sum((num_runs[top_y:cranium_top_y] >= 2) | (~fg_mask[top_y:cranium_top_y, cranium_cx])))
        has_ear_gap = gap_rows >= max(2, int(round(ear_zone_h * 0.45)))

    # Locate neck_y (cranium_bot_y): local minimum of combined EDT + width between cranium & lower body
    ny_lo = min(bot_y, int(round(cranium_cy + cranium_r * 0.45)))
    ny_hi = min(bot_y + 1, int(round(cranium_cy + cranium_r * 1.48)))
    w_norm = smooth_1d(max_run_w.astype(np.float32), win)
    if ny_hi > ny_lo + 1:
        e_seg = edt_smooth[ny_lo:ny_hi] / max(cranium_r, 1.0)
        w_seg = w_norm[ny_lo:ny_hi] / max(float(w_norm[cranium_cy]), 1.0)
        score_seg = 0.62 * e_seg + 0.38 * w_seg
        neck_rel = int(np.argmin(score_seg))
        neck_y = ny_lo + neck_rel
        neck_score = float(score_seg[neck_rel])
        has_edt_neck = neck_score < 0.88 and neck_y < bot_y - max(2, int(bbox_h * 0.08))
        cranium_bot_y = neck_y if has_edt_neck else min(bot_y, int(round(cranium_cy + cranium_r * 1.05)))
    else:
        cranium_bot_y = min(bot_y, int(round(cranium_cy + cranium_r * 1.05)))
        neck_y = cranium_bot_y
        has_edt_neck = False

    # Already-chibi / pet guard: never vertically head-stretch subjects whose cranium
    # already spans >= 42% (top-to-neck) or >= 36% (cranium diameter) of bbox height!
    already_chibi = (
        ((cranium_bot_y - top_y) / bbox_h >= 0.42)
        or ((2.0 * cranium_r) / bbox_h >= 0.36)
    )

    return {
        "edt": edt,
        "top_y": top_y,
        "bot_y": bot_y,
        "bbox_h": bbox_h,
        "cranium_cx": cranium_cx,
        "cranium_cy": cranium_cy,
        "cranium_r": cranium_r,
        "cranium_w": cranium_diam,
        "cranium_top_y": cranium_top_y,
        "cranium_bot_y": cranium_bot_y,
        "neck_y": neck_y,
        "has_edt_neck": has_edt_neck,
        "has_ear_gap": has_ear_gap,
        "already_chibi": already_chibi,
    }


def analyze_silhouette(
    rgb: np.ndarray,
    fg: np.ndarray,
) -> Dict[str, Any]:
    """Extract EDT cranium/neck geometry, silhouette width profile, skin/face metrics, waist, and leg split."""
    h, w = fg.shape
    ar = h / max(w, 1)

    cranium = analyze_cranium_and_neck(fg)

    widths = np.zeros(h, dtype=np.float32)
    fills = np.zeros(h, dtype=np.float32)
    two_legs = np.zeros(h, dtype=bool)
    for y in range(h):
        xs = np.nonzero(fg[y])[0]
        if len(xs) > 0:
            span = int(xs[-1] - xs[0] + 1)
            widths[y] = span / max(w, 1)
            fills[y] = len(xs) / max(w, 1)
            # Detect leg gap: two foreground runs separated by background gap in bottom half
            if span >= 6 and len(xs) < span - max(2, int(w * 0.05)):
                gaps = np.diff(xs)
                if np.any(gaps >= max(3, int(w * 0.06))):
                    two_legs[y] = True

    win = max(3, (h // 25) | 1)
    w_smooth = smooth_1d(widths, win)

    skin = detect_skin_mask(rgb, fg)
    upper_h = max(1, int(h * 0.42))
    upper_fg_cnt = max(1, int(np.sum(fg[:upper_h])))
    upper_skin = skin[:upper_h]
    skin_ratio_upper = float(np.sum(upper_skin)) / upper_fg_cnt

    # Skin in top 28% (full-body head zone)
    top28_h = max(1, int(h * 0.28))
    skin_top28_ratio = float(np.sum(skin[:top28_h])) / max(1, int(np.sum(fg[:top28_h])))

    # Skin vertical span in upper 65%
    skin_upper60 = skin[: max(1, int(h * 0.65))]
    sy_all, sx_all = np.nonzero(skin_upper60)
    if len(sy_all) >= max(8, int(np.sum(fg) * 0.008)):
        face_y0 = int(np.percentile(sy_all, 5))
        face_y1 = int(np.percentile(sy_all, 95))
        face_h_frac = (face_y1 - face_y0 + 1) / max(h, 1)
        face_cx_frac = float(np.mean(sx_all)) / max(w, 1)
    else:
        face_y0, face_y1, face_h_frac, face_cx_frac = 0, 0, 0.0, 0.5

    # Neck pinch: prefer exact EDT cranium_bot_y (never fooled by tall ears!)
    neck_y = int(cranium["cranium_bot_y"])
    head_peak = float(np.max(w_smooth[cranium["cranium_top_y"] : max(cranium["cranium_top_y"] + 1, neck_y)])) if neck_y > cranium["cranium_top_y"] else float(w_smooth[cranium["cranium_cy"]])
    sh_y1 = min(h, max(neck_y + 2, int(h * 0.55)))
    shoulder_peak = float(np.max(w_smooth[neck_y:sh_y1])) if sh_y1 > neck_y else 0.0
    neck_val = float(w_smooth[min(h - 1, neck_y)])
    has_neck_pinch = bool(
        cranium["has_edt_neck"]
        and (head_peak > neck_val * 1.05 or cranium["cranium_r"] > 0)
        and (shoulder_peak > neck_val * 1.12)
    )

    # Leg split fraction in lower 38%
    leg_zone = two_legs[int(h * 0.60) :]
    leg_split_frac = float(np.mean(leg_zone)) if len(leg_zone) > 0 else 0.0

    # Waist / hip split in [45%..68%]
    wy0, wy1 = int(h * 0.45), max(int(h * 0.45) + 2, int(h * 0.68))
    leg_starts = np.nonzero(two_legs[wy0:min(h, int(h * 0.72))])[0]
    if len(leg_starts) > 0:
        waist_y = int(np.clip(wy0 + int(leg_starts[0]) - int(h * 0.03), wy0, wy1))
    else:
        waist_y = wy0 + int(np.argmin(w_smooth[wy0:wy1]))

    return {
        "h": h,
        "w": w,
        "ar": ar,
        "w_smooth": w_smooth,
        "skin": skin,
        "skin_ratio_upper": skin_ratio_upper,
        "skin_top28_ratio": skin_top28_ratio,
        "face_y0": face_y0,
        "face_y1": face_y1,
        "face_h_frac": face_h_frac,
        "face_cx_frac": face_cx_frac,
        "neck_y": neck_y,
        "has_neck_pinch": has_neck_pinch,
        "waist_y": waist_y,
        "leg_split_frac": leg_split_frac,
        "head_peak": head_peak,
        "shoulder_peak": shoulder_peak,
        "cranium": cranium,
        "already_chibi": cranium["already_chibi"],
        "has_ear_gap": cranium["has_ear_gap"],
    }


def classify_framing(info: Dict[str, Any], requested_mode: str = "auto") -> str:
    if requested_mode != "auto":
        return requested_mode

    ar = info["ar"]
    skin_upper = info["skin_ratio_upper"]
    skin_top28 = info["skin_top28_ratio"]
    face_h_frac = info["face_h_frac"]
    has_neck = info["has_neck_pinch"]
    leg_split = info["leg_split_frac"]
    already_chibi = info.get("already_chibi", False)
    has_ear_gap = info.get("has_ear_gap", False)

    # 1. Full-body standing human (guarded by EDT already_chibi & ear-gap check so tall-eared pets
    #    like sitting Siamese cats with h/w > 1.45 are NEVER mistaken for standing humans!)
    if not already_chibi and not has_ear_gap and ar >= 1.55 and (
        (has_neck and (skin_top28 >= 0.06 or leg_split >= 0.15))
        or (skin_top28 >= 0.08 and face_h_frac <= 0.28)
        or (ar >= 1.95 and (skin_upper >= 0.05 or leg_split >= 0.20))
    ):
        return "full"

    # 2. Close-up portrait (head/face dominates the frame without a separate shoulder/neck pinch or animal ears)
    if not has_ear_gap and (
        (skin_upper >= 0.32 and ar <= 1.48 and not has_neck)
        or (
            skin_upper >= 0.14
            and (
                (face_h_frac >= 0.42 and ar <= 1.45)
                or (ar <= 1.32 and face_h_frac >= 0.32 and info["shoulder_peak"] <= info["head_peak"] * 1.15)
            )
        )
    ):
        return "portrait"

    # 3. Half-body / bust / waist-up human
    if not has_ear_gap and skin_upper >= 0.12 and ar >= 0.92 and face_h_frac >= 0.16:
        return "half"

    # 4. Pet vs Object
    w_smooth = info["w_smooth"]
    w_std = float(np.std(w_smooth[int(len(w_smooth) * 0.15) : max(2, int(len(w_smooth) * 0.85))]))
    if not has_ear_gap and w_std < 0.06 and ar <= 1.4:
        return "object"
    return "pet"


def mask_aware_resample(
    rgb: np.ndarray,
    fg: np.ndarray,
    target_w: int,
    target_h: int,
) -> Tuple[np.ndarray, np.ndarray]:
    """
    Downsample/resample (rgb, fg) to (target_h, target_w) strictly inside `fg`
    so background pixels NEVER bleed into character edges!
    """
    target_w = max(2, int(target_w))
    target_h = max(2, int(target_h))
    sh, sw = fg.shape
    if sh == 0 or sw == 0:
        return np.zeros((target_h, target_w, 3), dtype=np.uint8), np.zeros((target_h, target_w), dtype=bool)

    mask_f = fg.astype(np.float32)
    premul = rgb.astype(np.float32) * mask_f[..., None]

    # Use Pillow area-averaging (BOX when shrinking, BILINEAR when enlarging) on float channels
    resample_filter = Image.Resampling.BOX if (target_w < sw or target_h < sh) else Image.Resampling.BILINEAR

    def resize_ch(ch: np.ndarray) -> np.ndarray:
        im = Image.fromarray(ch, mode="F")
        return np.array(im.resize((target_w, target_h), resample_filter), dtype=np.float32)

    r_s = resize_ch(premul[..., 0])
    g_s = resize_ch(premul[..., 1])
    b_s = resize_ch(premul[..., 2])
    m_s = resize_ch(mask_f)

    out_mask = m_s >= 0.42
    denom = np.where(m_s > 1e-4, m_s, 1.0)
    out_rgb = np.stack([r_s / denom, g_s / denom, b_s / denom], axis=-1)
    out_rgb = np.clip(np.round(out_rgb), 0, 255).astype(np.uint8)
    out_rgb[~out_mask] = 0
    return out_rgb, out_mask


def paste_centered(
    dst_rgb: np.ndarray,
    dst_mask: np.ndarray,
    src_rgb: np.ndarray,
    src_mask: np.ndarray,
    dst_y0: int,
    dst_cx: int,
) -> None:
    """Paste (src_rgb, src_mask) centered at dst_cx starting at dst_y0."""
    H, W = dst_mask.shape
    sh, sw = src_mask.shape
    # Align by source horizontal centroid so asymmetric limbs don't shift the head off-center
    _, xs = np.nonzero(src_mask)
    src_cx = int(round(float(np.mean(xs)))) if len(xs) > 0 else sw // 2
    x0 = dst_cx - src_cx
    for sy in range(sh):
        dy = dst_y0 + sy
        if dy < 0 or dy >= H:
            continue
        for sx in range(sw):
            if not src_mask[sy, sx]:
                continue
            dx = x0 + sx
            if 0 <= dx < W:
                dst_rgb[dy, dx] = src_rgb[sy, sx]
                dst_mask[dy, dx] = True


def sample_median_color(rgb: np.ndarray, mask: np.ndarray, fallback: Tuple[int, int, int]) -> Tuple[int, int, int]:
    pts = rgb[mask]
    if len(pts) == 0:
        return fallback
    med = np.median(pts, axis=0)
    return (int(med[0]), int(med[1]), int(med[2]))


def flatten_bottom_feet(rgb: np.ndarray, mask: np.ndarray, bottom_y: int) -> None:
    """Ensure the lowest foot columns plant cleanly on a flat bottom row."""
    h, w = mask.shape
    ys, xs = np.nonzero(mask)
    if len(ys) == 0:
        return
    cur_bot = int(ys.max())
    # Extend foot columns that are within 2 logical px of the bottom down to cur_bot
    row_min = max(0, cur_bot - 2)
    for x in range(w):
        col_ys = np.nonzero(mask[row_min : cur_bot + 1, x])[0]
        if len(col_ys) > 0:
            lowest_y = row_min + int(col_ys[-1])
            if cur_bot - lowest_y <= 2:
                col_rgb = rgb[lowest_y, x]
                for y in range(lowest_y + 1, cur_bot + 1):
                    mask[y, x] = True
                    rgb[y, x] = col_rgb

    # Shift whole sprite vertically so cur_bot lands on bottom_y if needed
    shift = bottom_y - cur_bot
    if shift != 0:
        new_rgb = np.zeros_like(rgb)
        new_mask = np.zeros_like(mask)
        for y in range(h):
            ny = y + shift
            if 0 <= ny < h:
                new_rgb[ny] = rgb[y]
                new_mask[ny] = mask[y]
        rgb[:] = new_rgb
        mask[:] = new_mask


def smooth_horizontal_seam(
    rgb: np.ndarray,
    mask: np.ndarray,
    seam_y: int,
    x_min: Optional[int] = None,
    x_max: Optional[int] = None,
) -> None:
    """Bridge any tiny 1-px gap across a zone join (neck or waist) using neighbor colors."""
    h, w = mask.shape
    if seam_y <= 0 or seam_y >= h - 1:
        return
    lo = 1 if x_min is None else max(1, x_min)
    hi = w - 1 if x_max is None else min(w - 1, x_max)
    for x in range(lo, hi):
        if not mask[seam_y, x] and mask[seam_y - 1, x] and mask[seam_y + 1, x]:
            mask[seam_y, x] = True
            rgb[seam_y, x] = rgb[seam_y + 1, x]


def paste_aligned(
    dst_rgb: np.ndarray,
    dst_mask: np.ndarray,
    src_rgb: np.ndarray,
    src_mask: np.ndarray,
    dst_y0: int,
    dst_cx: int,
    align_rows: Optional[Tuple[int, int]] = None,
) -> None:
    """Paste (src_rgb, src_mask) aligned horizontally by centroid of `align_rows` (or full mask)."""
    H, W = dst_mask.shape
    sh, sw = src_mask.shape
    if align_rows is not None:
        r0 = max(0, min(sh - 1, align_rows[0]))
        r1 = max(r0 + 1, min(sh, align_rows[1]))
        _, xs = np.nonzero(src_mask[r0:r1])
    else:
        _, xs = np.nonzero(src_mask)
    if len(xs) == 0:
        _, xs = np.nonzero(src_mask)
    src_cx = int(round(float(np.mean(xs)))) if len(xs) > 0 else sw // 2
    x0 = dst_cx - src_cx
    for sy in range(sh):
        dy = dst_y0 + sy
        if dy < 0 or dy >= H:
            continue
        for sx in range(sw):
            if not src_mask[sy, sx]:
                continue
            dx = x0 + sx
            if 0 <= dx < W:
                dst_rgb[dy, dx] = src_rgb[sy, sx]
                dst_mask[dy, dx] = True


def detect_painted_eyes(
    rgb: np.ndarray,
    mask: np.ndarray,
    edt: np.ndarray,
    cranium: Dict[str, Any],
) -> Dict[str, Any]:
    """
    Bilateral painted-eye detector inside the eroded cranium disk (edt >= 1.5 logical px,
    100% inside fg). Handles +-1 logical px head tilt and dark-masked faces (NO L > 0.28
    rejection!). Extracts true (face_cx, eye_y, eye_dx), detected_iris_rgb, local_eyelid_rgb,
    and foreground-only eye_sockets_mask.
    """
    H, W = mask.shape
    ccx = int(cranium["cranium_cx"])
    ccy = int(cranium["cranium_cy"])
    cr = float(cranium["cranium_r"])
    c_top = int(cranium["cranium_top_y"])
    c_bot = int(cranium["cranium_bot_y"])

    yy, xx = np.mgrid[0:H, 0:W]
    in_disk = (
        mask
        & (edt >= 1.5)
        & (((xx - ccx) ** 2 + (yy - ccy) ** 2) <= (cr * 1.08) ** 2)
        & (yy >= max(0, c_top + 1))
        & (yy <= min(H - 1, c_bot - 1))
    )

    lab = rgb_to_oklab(rgb)
    chroma_map = np.hypot(lab[..., 1], lab[..., 2])

    # Median OKLab of central cranium disk (NO lightness rejection — works on dark masks!)
    disk_pts = lab[in_disk]
    if len(disk_pts) == 0:
        return {"detected": False}
    face_med_lab = np.median(disk_pts, axis=0)
    face_med_chroma = float(math.hypot(face_med_lab[1], face_med_lab[2]))

    # Local 5x5 surrounding-ring contrast + cranium-median contrast inside in_disk
    saliency = np.zeros((H, W), dtype=np.float32)
    dys, dxs = np.nonzero(in_disk)
    for y, x in zip(dys.tolist(), dxs.tolist()):
        y0, y1 = max(0, y - 3), min(H, y + 4)
        x0, x1 = max(0, x - 3), min(W, x + 4)
        sub_m = mask[y0:y1, x0:x1].copy()
        # Exclude immediate 3x3 center so ring measures surrounding eyelid/mask color
        cy0, cy1 = max(0, y - 1) - y0, min(H, y + 2) - y0
        cx0, cx1 = max(0, x - 1) - x0, min(W, x + 2) - x0
        sub_m[cy0:cy1, cx0:cx1] = False
        if np.any(sub_m):
            ring_med = np.median(lab[y0:y1, x0:x1][sub_m], axis=0)
            d_ring = float(np.linalg.norm(lab[y, x] - ring_med))
        else:
            d_ring = 0.0
        d_face = float(np.linalg.norm(lab[y, x] - face_med_lab))
        c_boost = max(0.0, float(chroma_map[y, x]) - face_med_chroma)
        saliency[y, x] = 0.65 * d_ring + 0.35 * d_face + 0.40 * c_boost

    # Search symmetric bilateral pairs (allowing +-1 logical px head tilt)
    ey_lo = max(c_top + 2, int(round(ccy - cr * 0.45)))
    ey_hi = min(c_bot - 2, int(round(ccy + cr * 0.32)))
    edx_lo = max(3, int(round(cr * 0.28)))
    edx_hi = max(edx_lo + 1, min(W // 2 - 1, int(round(cr * 0.72))))

    def patch_stats(py: int, px: int) -> Optional[Tuple[float, np.ndarray]]:
        y0, y1 = max(0, py - 1), min(H, py + 2)
        x0, x1 = max(0, px - 1), min(W, px + 2)
        pm = in_disk[y0:y1, x0:x1]
        if not np.any(pm):
            return None
        ps = saliency[y0:y1, x0:x1][pm]
        pl = lab[y0:y1, x0:x1][pm]
        k_top = min(3, len(ps))
        top_idx = np.argsort(-ps)[:k_top]
        return float(np.mean(ps[top_idx])), np.mean(pl[top_idx], axis=0)

    best_score = -1.0
    best_pair: Optional[Tuple[int, int, int, int, float, float]] = None

    for fcx in range(max(3, ccx - 2), min(W - 3, ccx + 3)):
        for ey in range(ey_lo, ey_hi + 1):
            for edx in range(edx_lo, edx_hi + 1):
                ex_l = fcx - edx
                ex_r = fcx + edx
                if ex_l < 1 or ex_r >= W - 1:
                    continue
                for dy_tilt in (0, -1, 1):
                    ey_l = ey
                    ey_r = ey + dy_tilt
                    if not (0 <= ey_l < H and 0 <= ey_r < H):
                        continue
                    if not (in_disk[ey_l, ex_l] and in_disk[ey_r, ex_r]):
                        continue
                    st_l = patch_stats(ey_l, ex_l)
                    st_r = patch_stats(ey_r, ex_r)
                    if st_l is None or st_r is None:
                        continue
                    s_l, lab_l = st_l
                    s_r, lab_r = st_r
                    min_s = min(s_l, s_r)
                    if min_s < 0.14:
                        continue
                    # Bilateral color similarity between left & right painted eyes
                    col_diff = float(np.linalg.norm(lab_l - lab_r))
                    sim = math.exp(-col_diff / 0.14)
                    if sim < 0.55:
                        continue
                    # Nose bridge separation: center between eyes must be less salient than eyes
                    by0, by1 = max(0, ey - 1), min(H, ey + 2)
                    bridge_m = in_disk[by0:by1, max(0, fcx - 1) : min(W, fcx + 2)]
                    bridge_s = float(np.mean(saliency[by0:by1, max(0, fcx - 1) : min(W, fcx + 2)][bridge_m])) if np.any(bridge_m) else 0.0
                    if bridge_s >= 0.72 * min_s:
                        continue
                    score = min_s * sim * (1.0 - 0.06 * abs(dy_tilt)) * (1.0 - 0.03 * abs(fcx - ccx))
                    if score > best_score:
                        best_score = score
                        best_pair = (fcx, ey, edx, dy_tilt, min_s, sim)

    if best_pair is None:
        return {"detected": False}

    fcx, ey, edx, dy_tilt, _, _ = best_pair
    ex_l, ey_l = fcx - edx, ey
    ex_r, ey_r = fcx + edx, ey + dy_tilt
    eye_y_avg = int(round(0.5 * (ey_l + ey_r)))

    # 1. Sample immediate foreground surround ring (r in [2.3..5.2]) for local_eyelid_rgb (NO L > 0.28 cutoff!)
    d_l = np.hypot(xx - ex_l, yy - ey_l)
    d_r = np.hypot(xx - ex_r, yy - ey_r)
    d_min = np.minimum(d_l, d_r)
    ring_mask = mask & (d_min >= 2.3) & (d_min <= 5.2) & (yy >= c_top) & (yy <= c_bot)
    # Exclude pixels with high eye-like saliency from the eyelid surround sample
    clean_ring = ring_mask & (saliency < 0.16)
    if np.sum(clean_ring) < 6:
        clean_ring = ring_mask
    if np.any(clean_ring):
        med = np.median(rgb[clean_ring], axis=0)
        local_eyelid_rgb = (int(med[0]), int(med[1]), int(med[2]))
    else:
        med = np.median(rgb[in_disk], axis=0)
        local_eyelid_rgb = (int(med[0]), int(med[1]), int(med[2]))

    eyelid_lab = rgb_to_oklab(np.array(local_eyelid_rgb, dtype=np.float32))

    # 2. Build foreground-only eye_sockets_mask strictly inside mask & (edt >= 1.0)
    dist_from_eyelid = np.linalg.norm(lab - eyelid_lab[None, None, :], axis=-1)
    socket_r = min(3.0, max(2.2, edx * 0.55))
    eye_sockets_mask = (
        mask
        & (edt >= 1.0)
        & (
            ((d_min <= socket_r) & (dist_from_eyelid >= 0.09))
            | (d_min <= 1.5)
        )
    )

    # 3. Extract chromatic iris color from detected eye sockets (e.g. Siamese sky-blue #74adca!)
    detected_iris_rgb: Optional[Tuple[int, int, int]] = None
    sock_pts_rgb = rgb[eye_sockets_mask]
    sock_pts_lab = lab[eye_sockets_mask]
    if len(sock_pts_rgb) > 0:
        s_ch = np.hypot(sock_pts_lab[:, 1], sock_pts_lab[:, 2])
        s_dist = np.linalg.norm(sock_pts_lab - eyelid_lab[None, :], axis=1)
        # Chromatic iris pixels distinct from eyelid/mask (allows bright sky-blue up to L <= 0.88!)
        iris_cand = (s_ch >= 0.055) & (s_dist >= 0.12) & (sock_pts_lab[:, 0] >= 0.18) & (sock_pts_lab[:, 0] <= 0.88)
        if np.sum(iris_cand) >= 2:
            cand_rgb = sock_pts_rgb[iris_cand]
            cand_ch = s_ch[iris_cand]
            # Pick the more saturated half so pale rim antialiasing doesn't wash out iris hue
            keep = cand_ch >= np.percentile(cand_ch, 45)
            med_iris = np.median(cand_rgb[keep] if np.any(keep) else cand_rgb, axis=0)
            detected_iris_rgb = (int(med_iris[0]), int(med_iris[1]), int(med_iris[2]))

    return {
        "detected": True,
        "face_cx": fcx,
        "eye_y": eye_y_avg,
        "eye_dx": edx,
        "ey_l": ey_l,
        "ex_l": ex_l,
        "ey_r": ey_r,
        "ex_r": ex_r,
        "local_eyelid_rgb": local_eyelid_rgb,
        "detected_iris_rgb": detected_iris_rgb,
        "eye_sockets_mask": eye_sockets_mask,
    }


def inpaint_sockets_foreground_only(
    rgb: np.ndarray,
    mask: np.ndarray,
    edt: np.ndarray,
    sockets_mask: np.ndarray,
    fallback_rgb: Tuple[int, int, int],
    passes: int = 6,
) -> np.ndarray:
    """
    Inpaint ONLY detected painted-eye socket pixels strictly inside fg (edt >= 1.0)
    via iterative foreground-only neighbor diffusion. NEVER modifies transparent pixels!
    """
    out = rgb.astype(np.float32).copy()
    valid_sock = sockets_mask & mask & (edt >= 1.0)
    if not np.any(valid_sock):
        return rgb.copy()

    H, W = mask.shape
    known = mask & (~valid_sock)
    # Seed socket pixels with local eyelid color so even interior pixels converge smoothly
    out[valid_sock] = np.array(fallback_rgb, dtype=np.float32)

    ys, xs = np.nonzero(valid_sock)
    coords = list(zip(ys.tolist(), xs.tolist()))

    # Iteratively diffuse from surrounding known foreground pixels inward
    cur_known = known.copy()
    for _ in range(passes):
        nxt = out.copy()
        nxt_known = cur_known.copy()
        for y, x in coords:
            acc = np.zeros(3, dtype=np.float32)
            wsum = 0.0
            for dy in (-1, 0, 1):
                ny = y + dy
                if ny < 0 or ny >= H:
                    continue
                for dx in (-1, 0, 1):
                    if dy == 0 and dx == 0:
                        continue
                    nx = x + dx
                    if 0 <= nx < W and mask[ny, nx]:
                        wt = 2.0 if cur_known[ny, nx] else 0.5
                        acc += out[ny, nx] * wt
                        wsum += wt
            if wsum > 0.0:
                nxt[y, x] = acc / wsum
                if wsum >= 2.0:
                    nxt_known[y, x] = True
        out = nxt
        cur_known = nxt_known

    res = np.clip(np.round(out), 0, 255).astype(np.uint8)
    # Strictly preserve outside-mask transparency
    res[~mask] = 0
    return res


def normalize_character_grid(
    rgba_fg: np.ndarray,
    fg_mask: np.ndarray,
    mode: str,
    info: Dict[str, Any],
) -> Dict[str, Any]:
    """
    Build the normalized 1x logical character canvas (content inside <= 50x46,
    canvas 54x46 -> after 1-px ink outline & 2x2 upscale: 112x96 <= 118x96).

    - Enforces EDT already_chibi guard even when `--mode full` is passed!
    - Runs exact 2D EDT cranium/neck analysis + bilateral painted-eye detection +
      foreground-only socket inpainting + dark-mask-friendly faceTone sampling.
    """
    rgb = rgba_fg[..., :3]
    H_in, W_in = fg_mask.shape

    # Logical canvas (before 1-px outline; 54x46 -> +2 outline = 56x48 -> 2x2 = 112x96)
    LOG_W = 54
    LOG_H = 46
    cx = LOG_W // 2
    bottom_row = LOG_H - 1

    canvas_rgb = np.zeros((LOG_H, LOG_W, 3), dtype=np.uint8)
    canvas_mask = np.zeros((LOG_H, LOG_W), dtype=bool)

    skin_in = info["skin"]
    cranium_in = info.get("cranium") or analyze_cranium_and_neck(fg_mask)
    already_chibi = bool(cranium_in["already_chibi"])
    effective_mode = mode

    # Already-chibi guard: never apply 3-band tall-human head-stretching to already-chibi/pet proportions!
    if mode == "full" and not already_chibi:
        # True tall standing human: split at exact EDT cranium_bot_y (neck_y), never blind top %!
        y_neck = int(np.clip(cranium_in["cranium_bot_y"], int(H_in * 0.08), int(H_in * 0.40)))
        y_waist = int(np.clip(info["waist_y"], max(y_neck + 6, int(H_in * 0.45)), int(H_in * 0.68)))

        head_rgb_raw, head_m_raw = crop_to_mask(rgb[:y_neck], fg_mask[:y_neck])
        torso_rgb_raw, torso_m_raw = crop_to_mask(rgb[max(0, y_neck - 2) : y_waist], fg_mask[max(0, y_neck - 2) : y_waist])
        legs_rgb_raw, legs_m_raw = crop_to_mask(rgb[max(0, y_waist - 1) :], fg_mask[max(0, y_waist - 1) :])

        h_head = 23   # ~51% of 45
        h_torso = 14  # ~31% of 45
        h_legs = 9    # ~20% (1 px overlap at waist -> total height 45)

        head_ar = head_m_raw.shape[1] / max(head_m_raw.shape[0], 1)
        w_head = int(np.clip(round(h_head * max(head_ar * 1.12, 0.96)), 23, 33))

        torso_ar = torso_m_raw.shape[1] / max(torso_m_raw.shape[0], 1)
        w_torso = int(np.clip(round(h_torso * max(torso_ar * 1.15, 1.35)), 22, 34))

        w_legs = int(np.clip(round(w_torso * 0.78), 16, 26))

        h_rgb, h_m = mask_aware_resample(head_rgb_raw, head_m_raw, w_head, h_head)
        t_rgb, t_m = mask_aware_resample(torso_rgb_raw, torso_m_raw, w_torso, h_torso)
        l_rgb, l_m = mask_aware_resample(legs_rgb_raw, legs_m_raw, w_legs, h_legs)

        y_head0 = 1
        y_torso0 = y_head0 + h_head - 1
        y_legs0 = y_torso0 + h_torso - 1
        overflow = (y_legs0 + h_legs) - LOG_H
        if overflow > 0:
            y_legs0 -= overflow
            y_torso0 = max(y_head0 + h_head - 2, y_torso0 - overflow)

        # Align bands by their neck / waist X-centroids so head, collar, and hips stay plumb
        paste_aligned(canvas_rgb, canvas_mask, l_rgb, l_m, y_legs0, cx, align_rows=(0, 3))
        paste_aligned(canvas_rgb, canvas_mask, t_rgb, t_m, y_torso0, cx, align_rows=(0, 3))
        paste_aligned(canvas_rgb, canvas_mask, h_rgb, h_m, y_head0, cx, align_rows=(max(0, h_head - 3), h_head))

        neck_half = max(5, w_head // 4)
        smooth_horizontal_seam(canvas_rgb, canvas_mask, y_torso0, cx - neck_half, cx + neck_half + 1)
        smooth_horizontal_seam(canvas_rgb, canvas_mask, y_legs0)
        flatten_bottom_feet(canvas_rgb, canvas_mask, bottom_row)

        head_y0, head_y1 = y_head0, y_head0 + h_head
        torso_y0, legs_y0 = y_torso0, y_legs0

    elif mode == "half":
        y_neck = int(
            np.clip(
                cranium_in["cranium_bot_y"] if cranium_in["has_edt_neck"] else (info["face_y1"] + int(H_in * 0.04) if info["face_y1"] > 0 else int(H_in * 0.50)),
                int(H_in * 0.30),
                int(H_in * 0.68),
            )
        )
        head_rgb_raw, head_m_raw = crop_to_mask(rgb[:y_neck], fg_mask[:y_neck])
        torso_rgb_raw, torso_m_raw = crop_to_mask(rgb[max(0, y_neck - 2) :], fg_mask[max(0, y_neck - 2) :])

        h_head = 25
        h_torso = 14

        head_ar = head_m_raw.shape[1] / max(head_m_raw.shape[0], 1)
        w_head = int(np.clip(round(h_head * max(head_ar * 1.05, 0.95)), 24, 34))
        torso_ar = torso_m_raw.shape[1] / max(torso_m_raw.shape[0], 1)
        w_torso = int(np.clip(round(h_torso * max(torso_ar * 1.05, 1.45)), 24, 36))

        h_rgb, h_m = mask_aware_resample(head_rgb_raw, head_m_raw, w_head, h_head)
        t_rgb, t_m = mask_aware_resample(torso_rgb_raw, torso_m_raw, w_torso, h_torso)

        y_head0 = 1
        y_torso0 = y_head0 + h_head - 1
        y_legs0 = y_torso0 + h_torso - 1

        lower_col = sample_median_color(t_rgb[-4:], t_m[-4:], (65, 75, 95))
        pants_col = shift_oklab_lightness(lower_col, -0.14, 0.85)
        shoe_col = shift_oklab_lightness(lower_col, -0.26, 0.70)
        _draw_chibi_feet(canvas_rgb, canvas_mask, cx, y_legs0, bottom_row, max(14, w_torso // 2), pants_col, shoe_col)

        paste_aligned(canvas_rgb, canvas_mask, t_rgb, t_m, y_torso0, cx, align_rows=(0, 3))
        paste_aligned(canvas_rgb, canvas_mask, h_rgb, h_m, y_head0, cx, align_rows=(max(0, h_head - 3), h_head))
        neck_half = max(5, w_head // 4)
        smooth_horizontal_seam(canvas_rgb, canvas_mask, y_torso0, cx - neck_half, cx + neck_half + 1)
        smooth_horizontal_seam(canvas_rgb, canvas_mask, y_legs0)
        flatten_bottom_feet(canvas_rgb, canvas_mask, bottom_row)

        head_y0, head_y1 = y_head0, y_head0 + h_head
        torso_y0, legs_y0 = y_torso0, y_legs0

    elif mode == "portrait":
        h_head = 28
        head_ar = W_in / max(H_in, 1)
        w_head = int(np.clip(round(h_head * np.clip(head_ar * 1.02, 0.90, 1.32)), 25, 36))
        h_rgb, h_m = mask_aware_resample(rgb, fg_mask, w_head, h_head)

        y_head0 = 1
        y_torso0 = y_head0 + h_head - 1
        y_legs0 = LOG_H - 6

        bot_band_m = fg_mask[int(H_in * 0.82) :]
        bot_band_rgb = rgb[int(H_in * 0.82) :]
        non_skin_bot = bot_band_m & ~skin_in[int(H_in * 0.82) :]
        if np.sum(non_skin_bot) >= 12:
            shirt_col = sample_median_color(bot_band_rgb, non_skin_bot, (78, 122, 185))
        else:
            shirt_col = shift_oklab_lightness(sample_median_color(rgb, fg_mask, (90, 120, 170)), -0.10, 1.15)
        collar_col = shift_oklab_lightness(shirt_col, 0.16, 0.9)
        pants_col = shift_oklab_lightness(shirt_col, -0.20, 0.8)
        shoe_col = shift_oklab_lightness(shirt_col, -0.32, 0.65)

        torso_w = int(np.clip(round(w_head * 0.84), 20, 30))
        _draw_chibi_torso_and_feet(
            canvas_rgb,
            canvas_mask,
            cx,
            y_torso0,
            y_legs0,
            bottom_row,
            torso_w,
            shirt_col,
            collar_col,
            pants_col,
            shoe_col,
        )
        paste_centered(canvas_rgb, canvas_mask, h_rgb, h_m, y_head0, cx)
        smooth_horizontal_seam(canvas_rgb, canvas_mask, y_torso0)
        flatten_bottom_feet(canvas_rgb, canvas_mask, bottom_row)

        head_y0, head_y1 = y_head0, y_head0 + h_head
        torso_y0, legs_y0 = y_torso0, y_legs0

    else:
        # Pet / Object / already-chibi subjects: preserve natural silhouette aspect ratio inside 50x44
        max_w, max_h = 50, 44
        scale = min(max_w / max(W_in, 1), max_h / max(H_in, 1))
        tw = max(14, int(round(W_in * scale)))
        th = max(14, int(round(H_in * scale)))
        s_rgb, s_m = mask_aware_resample(rgb, fg_mask, tw, th)
        y0 = LOG_H - th
        paste_centered(canvas_rgb, canvas_mask, s_rgb, s_m, y0, cx)
        flatten_bottom_feet(canvas_rgb, canvas_mask, bottom_row)

        head_y0 = y0
        head_y1 = y0 + int(round(th * 0.58))
        torso_y0 = head_y1
        legs_y0 = y0 + int(round(th * 0.82))

    # Run exact 2D EDT cranium/neck geometry on the normalized 1x logical canvas!
    edt_log = compute_edt_2d(canvas_mask)
    cranium_log = analyze_cranium_and_neck(canvas_mask, edt_log)

    # For pet/object/already-chibi, use exact EDT cranium bounds (ignoring tall ears above cranium_top_y!)
    if mode not in ("full", "half", "portrait") or (mode == "full" and already_chibi):
        cranium_top_y = int(cranium_log["cranium_top_y"])
        head_y0 = cranium_top_y
        head_y1 = int(np.clip(cranium_log["cranium_bot_y"], cranium_top_y + 8, LOG_H - 4))
        torso_y0 = head_y1
        legs_y0 = min(LOG_H - 3, head_y1 + max(4, int(round((LOG_H - head_y1) * 0.55))))
    else:
        # For human chibi modes, cranium_top_y is still the solid crown (respecting any tall hat/ears)
        cranium_top_y = int(np.clip(cranium_log["cranium_top_y"], head_y0, head_y0 + 6))

    # Measure cranium width at cranium center
    ccx = int(cranium_log["cranium_cx"])
    ccy = int(cranium_log["cranium_cy"])
    cr = float(cranium_log["cranium_r"])

    # Run bilateral painted-eye detector inside eroded cranium disk (edt >= 1.5 logical px)
    eye_det = detect_painted_eyes(canvas_rgb, canvas_mask, edt_log, cranium_log)
    painted_eyes_detected = bool(eye_det.get("detected", False))
    eye_sockets_mask = eye_det.get("eye_sockets_mask") if painted_eyes_detected else None

    if painted_eyes_detected:
        head_cx = int(eye_det["face_cx"])
        eye_y = int(eye_det["eye_y"])
        eye_dx_det = int(eye_det["eye_dx"])
    else:
        # Fallback: place eyes cleanly on the EDT cranium circle (never in ear gaps!)
        h_span = max(8, head_y1 - head_y0)
        if mode in ("full", "half", "portrait") and not (mode == "full" and already_chibi):
            eye_y = int(np.clip(head_y0 + round(h_span * 0.56), head_y0 + 5, head_y1 - 5))
        else:
            eye_y = int(np.clip(ccy, cranium_top_y + 3, max(cranium_top_y + 4, head_y1 - 4)))
        head_cx = ccx
        eye_dx_det = None

    # Measure inner cranium width at eye_y (using the contiguous run containing head_cx!)
    eye_runs = _row_contiguous_runs(canvas_mask[int(np.clip(eye_y, 0, LOG_H - 1))], min_len=1)
    cranium_w = int(cranium_log["cranium_w"])
    for s, e in eye_runs:
        if s <= head_cx <= e:
            cranium_w = e - s + 1
            if not painted_eyes_detected:
                head_cx = int(round(0.5 * (s + e)))
            break

    # 3-tier proportional eye & mouth template selection based on cranium_w:
    #   compact: 12x14 virtual (6x7 logical)   when cranium_w < 22
    #   medium:  16x18 virtual (8x9 logical)   when 22 <= cranium_w < 32
    #   large:   20x24 virtual (10x12 logical) when cranium_w >= 32
    if cranium_w < 22:
        eye_tier = "compact"
        eye_log_w, eye_log_h = 6, 7
    elif cranium_w < 32:
        eye_tier = "medium"
        eye_log_w, eye_log_h = 8, 9
    else:
        eye_tier = "large"
        eye_log_w, eye_log_h = 10, 12

    min_dx = max(3, (eye_log_w // 2) + 1)
    max_dx = max(min_dx, (cranium_w // 2) - (eye_log_w // 2))
    if eye_dx_det is not None:
        eye_dx = int(np.clip(eye_dx_det, min_dx, max(min_dx, max_dx + 1)))
    else:
        eye_dx = int(np.clip(round(cranium_w * 0.24), min_dx, max_dx))

    mouth_y = int(
        np.clip(
            eye_y + (eye_log_h // 2) + (1 if eye_tier == "compact" else 2),
            eye_y + 4,
            min(LOG_H - 4, head_y1 - 2),
        )
    )

    # Sample local_eyelid_rgb (faceTone) with ZERO L > 0.28 lightness rejection!
    if painted_eyes_detected:
        face_skin_rgb = eye_det["local_eyelid_rgb"]
        iris_rgb = eye_det["detected_iris_rgb"]
        # Foreground-only socket inpainting BEFORE quantization (removes painted eyes cleanly,
        # never painting onto transparent `.` pixels and never creating 4 eyes!)
        canvas_rgb = inpaint_sockets_foreground_only(
            canvas_rgb,
            canvas_mask,
            edt_log,
            eye_sockets_mask,
            fallback_rgb=face_skin_rgb,
            passes=6,
        )
    else:
        # Sample immediate foreground surround around eye centers (NO lightness cutoff!)
        yy_g, xx_g = np.mgrid[0:LOG_H, 0:LOG_W]
        d_el = np.hypot(xx_g - (head_cx - eye_dx), yy_g - eye_y)
        d_er = np.hypot(xx_g - (head_cx + eye_dx), yy_g - eye_y)
        surround_m = (
            canvas_mask
            & (edt_log >= 1.0)
            & (np.minimum(d_el, d_er) <= max(4.5, eye_log_w * 0.65))
            & (yy_g >= cranium_top_y)
            & (yy_g <= head_y1)
        )
        face_pts = canvas_rgb[surround_m]
        if len(face_pts) > 0:
            med = np.median(face_pts, axis=0)
            face_skin_rgb = (int(med[0]), int(med[1]), int(med[2]))
        else:
            face_skin_rgb = sample_median_color(canvas_rgb, canvas_mask, (180, 150, 130))
        iris_rgb = _detect_iris_color(canvas_rgb, canvas_mask, head_cx, eye_y, eye_dx, face_skin_rgb)

    # Sample hair/top color from top of cranium/head
    h_span_top = max(4, head_y1 - head_y0)
    hair_slice_y1 = min(LOG_H, head_y0 + max(4, int(h_span_top * 0.30)))
    hair_mask = np.zeros_like(canvas_mask)
    hair_mask[head_y0:hair_slice_y1, :] = canvas_mask[head_y0:hair_slice_y1, :]
    hair_rgb = sample_median_color(canvas_rgb, hair_mask, shift_oklab_lightness(face_skin_rgb, -0.25, 0.9))

    return {
        "rgb": canvas_rgb,
        "mask": canvas_mask,
        "edt": edt_log,
        "mode": effective_mode,
        "already_chibi": already_chibi,
        "head_y0": head_y0,
        "head_y1": head_y1,
        "cranium_top_y": cranium_top_y,
        "head_cx": head_cx,
        "eye_y": eye_y,
        "eye_dx": eye_dx,
        "mouth_y": mouth_y,
        "eye_tier": eye_tier,
        "use_large_eyes": eye_tier == "large",
        "face_w": cranium_w,
        "face_skin_rgb": face_skin_rgb,
        "hair_rgb": hair_rgb,
        "iris_rgb": iris_rgb,
        "painted_eyes_detected": painted_eyes_detected,
        "eye_sockets_mask": eye_sockets_mask,
        "has_ear_gap": bool(cranium_log["has_ear_gap"]),
        "torso_y0": torso_y0,
        "legs_y0": legs_y0,
    }


def _draw_chibi_feet(
    rgb: np.ndarray,
    mask: np.ndarray,
    cx: int,
    y_legs0: int,
    bottom_row: int,
    half_span: int,
    pants_col: Tuple[int, int, int],
    shoe_col: Tuple[int, int, int],
) -> None:
    H, W = mask.shape
    leg_w = max(4, min(6, half_span // 2))
    gap = max(2, min(4, half_span // 3))
    shoe_y = max(y_legs0 + 1, bottom_row - 2)
    for side in (-1, 1):
        lx0 = cx + (gap // 2 if side > 0 else -(gap // 2) - leg_w)
        lx1 = lx0 + leg_w
        for y in range(max(0, y_legs0), min(H, bottom_row + 1)):
            is_shoe = y >= shoe_y
            sx0 = lx0 - (1 if is_shoe and side < 0 else 0)
            sx1 = lx1 + (1 if is_shoe and side > 0 else 0)
            col = shoe_col if is_shoe else pants_col
            for x in range(max(0, sx0), min(W, sx1)):
                mask[y, x] = True
                rgb[y, x] = col


def _draw_chibi_torso_and_feet(
    rgb: np.ndarray,
    mask: np.ndarray,
    cx: int,
    y_torso0: int,
    y_legs0: int,
    bottom_row: int,
    torso_w: int,
    shirt_col: Tuple[int, int, int],
    collar_col: Tuple[int, int, int],
    pants_col: Tuple[int, int, int],
    shoe_col: Tuple[int, int, int],
) -> None:
    H, W = mask.shape
    half_w = torso_w // 2
    for y in range(max(0, y_torso0), min(H, y_legs0 + 1)):
        t = (y - y_torso0) / max(1, y_legs0 - y_torso0)
        # Slightly rounded shoulders widening into sleeves and tapering cleanly at hem
        row_half = int(round(half_w * (0.78 + 0.22 * math.sin(min(1.0, t * 1.15) * math.pi * 0.72))))
        for x in range(max(0, cx - row_half), min(W, cx + row_half + 1)):
            mask[y, x] = True
            if y <= y_torso0 + 2 and abs(x - cx) <= 3:
                rgb[y, x] = collar_col
            else:
                rgb[y, x] = shirt_col
    _draw_chibi_feet(rgb, mask, cx, y_legs0, bottom_row, max(8, half_w - 2), pants_col, shoe_col)


def _detect_iris_color(
    rgb: np.ndarray,
    mask: np.ndarray,
    head_cx: int,
    eye_y: int,
    eye_dx: int,
    face_rgb: Tuple[int, int, int],
) -> Optional[Tuple[int, int, int]]:
    """Sample vivid iris color around expected eye positions if distinct from skin & near-black."""
    H, W = mask.shape
    pts: List[np.ndarray] = []
    for side in (-1, 1):
        ex = head_cx + side * eye_dx
        y0, y1 = max(0, eye_y - 2), min(H, eye_y + 3)
        x0, x1 = max(0, ex - 2), min(W, ex + 3)
        sub_m = mask[y0:y1, x0:x1]
        if np.any(sub_m):
            pts.append(rgb[y0:y1, x0:x1][sub_m])
    if not pts:
        return None
    all_pts = np.concatenate(pts, axis=0)
    lab = rgb_to_oklab(all_pts)
    face_lab = rgb_to_oklab(np.array(face_rgb, dtype=np.float32))
    chroma = np.hypot(lab[:, 1], lab[:, 2])
    dist_face = np.linalg.norm(lab - face_lab[None, :], axis=1)
    # Vivid iris candidate: moderately dark/mid lightness, noticeable chroma, distinct from skin
    cand = (lab[:, 0] >= 0.22) & (lab[:, 0] <= 0.68) & (chroma >= 0.065) & (dist_face >= 0.14)
    if np.sum(cand) >= 2:
        med = np.median(all_pts[cand], axis=0)
        return (int(med[0]), int(med[1]), int(med[2]))
    return None


# ============================================================================
# 5. Stage 3 — Perceptual OKLab Quantization & 3-Tone Cel-Shaded Pixel Art
# ============================================================================


def despeckle_grid(grid: np.ndarray, mask: np.ndarray, passes: int = 2) -> np.ndarray:
    """3x3 majority despeckling on the 1x logical grid strictly inside `mask`."""
    h, w = grid.shape
    out = grid.copy()
    for _ in range(passes):
        nxt = out.copy()
        for y in range(h):
            for x in range(w):
                if not mask[y, x]:
                    continue
                val = out[y, x]
                same = 0
                neighbors: List[int] = []
                for dy in (-1, 0, 1):
                    ny = y + dy
                    if ny < 0 or ny >= h:
                        continue
                    for dx in (-1, 0, 1):
                        if dy == 0 and dx == 0:
                            continue
                        nx = x + dx
                        if 0 <= nx < w and mask[ny, nx]:
                            nv = int(out[ny, nx])
                            neighbors.append(nv)
                            if nv == val:
                                same += 1
                if same <= 1 and len(neighbors) >= 3:
                    nxt[y, x] = Counter(neighbors).most_common(1)[0][0]
        out = nxt
    return out


def quantize_and_shade(
    norm: Dict[str, Any],
    smoke_prop: bool = False,
) -> Dict[str, Any]:
    """
    Quantize the 1x logical character in OKLab into a crisp 10-14 color palette,
    clean eye/mouth face zones, apply 3x3 despeckling & top-left/bottom-right
    cel-shading, and return the logical key grid + palette + char mapping.
    """
    rgb = norm["rgb"].copy()
    mask = norm["mask"].copy()
    H, W = mask.shape

    # Extract opaque pixels and quantize in OKLab into 6 core subject clusters
    opaque_rgb = rgb[mask]
    opaque_lab = rgb_to_oklab(opaque_rgb)
    n_clusters = 6 if not smoke_prop else 5
    centers_lab, _ = kmeans_pp(opaque_lab, k=n_clusters, max_iter=20, seed=13)

    # Merge perceptually near-duplicate clusters (delta OKLab < 0.055)
    merged: List[np.ndarray] = []
    for c in centers_lab:
        if all(float(np.linalg.norm(c - m)) >= 0.055 for m in merged):
            merged.append(c)
    centers_lab = np.array(merged, dtype=np.float32)

    # Re-assign all opaque pixels to merged centers
    diff = opaque_lab[:, None, :] - centers_lab[None, :, :]
    labels = np.argmin(np.sum(diff * diff, axis=2), axis=1)

    # Find dominant cluster -> becomes `"body"`
    counts = np.bincount(labels, minlength=len(centers_lab))
    body_idx = int(np.argmax(counts))
    body_rgb = tuple(int(v) for v in oklab_to_rgb(centers_lab[body_idx]))

    # Build semantic palette (target 10-14 crisp #RRGGBB colors!)
    hi_rgb = shift_oklab_lightness(body_rgb, +0.22, 0.92)
    shade_rgb = shift_oklab_lightness(body_rgb, -0.18, 0.95)
    ink_rgb = make_ink_color(body_rgb)
    face_rgb = norm["face_skin_rgb"]

    colors: Dict[str, str] = {
        "ink": rgb_to_hex(ink_rgb),
        "body": rgb_to_hex(body_rgb),
        "hi": rgb_to_hex(hi_rgb),
        "shade": rgb_to_hex(shade_rgb),
        "face": rgb_to_hex(face_rgb),
        "eyeBg": "#ffffff",
        "mouthIn": "#59202e",
        "pink": "#ff7a98",
        "gold": "#ffd64a",
    }

    # Add optional iris color if vivid and distinct from ink
    iris_rgb = norm["iris_rgb"]
    if iris_rgb is not None:
        colors["iris"] = rgb_to_hex(iris_rgb)
    else:
        iris_col_name = "ink"

    iris_col_name = "iris" if "iris" in colors else "ink"

    # Add remaining distinct quantized subject clusters (keep total colors strictly 10-14!)
    # Reserve 1-2 slots for high-chroma minority clusters (e.g. vivid shoes, ties, glasses, badges)
    # covering >= 1.5% of foreground pixels so small signature accents are never washed out.
    max_colors = 12 if smoke_prop else 14
    extra_names: List[str] = []
    extra_rgbs: List[Tuple[int, int, int]] = []

    order = np.argsort(-counts).tolist()
    existing_labs = [rgb_to_oklab(np.array(hex_to_rgb(hx), dtype=np.float32)) for hx in (
        colors["ink"], colors["body"], colors["hi"], colors["shade"], colors["face"]
    )]
    slot_names = ["c1", "c2", "c3", "c4", "c5"]
    n_slots = min(len(slot_names), max(0, max_colors - len(colors)))
    slot_i = 0

    def try_add_cluster(c_lab: np.ndarray, min_full_dist: float = 0.055, min_ab_dist: float = 0.0) -> bool:
        nonlocal slot_i
        if len(colors) >= max_colors or slot_i >= len(slot_names):
            return False
        if min(float(np.linalg.norm(c_lab - el)) for el in existing_labs) < min_full_dist:
            return False
        if min_ab_dist > 0.0:
            ab_d = min(float(math.hypot(c_lab[1] - el[1], c_lab[2] - el[2])) for el in existing_labs)
            if ab_d < min_ab_dist:
                return False
        c_rgb = tuple(int(v) for v in oklab_to_rgb(c_lab))
        cname = slot_names[slot_i]
        slot_i += 1
        colors[cname] = rgb_to_hex(c_rgb)
        extra_names.append(cname)
        extra_rgbs.append(c_rgb)
        existing_labs.append(c_lab)
        return True

    # Discover high-chroma minority candidates (chroma > 0.09, >= 1.5% of foreground pixels)
    min_accent_px = max(4, int(round(0.015 * len(opaque_lab))))
    chromas = np.hypot(opaque_lab[:, 1], opaque_lab[:, 2])
    hc_mask = chromas > 0.09
    hc_candidates: List[Tuple[float, np.ndarray]] = []
    if int(np.sum(hc_mask)) >= min_accent_px:
        hc_pts = opaque_lab[hc_mask]
        k_hc = min(4, max(1, len(hc_pts) // max(4, min_accent_px // 2)))
        hc_centers, hc_labels = kmeans_pp(hc_pts, k=k_hc, max_iter=16, seed=29)
        for j in range(len(hc_centers)):
            cnt_j = int(np.sum(hc_labels == j))
            if cnt_j < min_accent_px:
                continue
            ch_j = float(math.hypot(hc_centers[j, 1], hc_centers[j, 2]))
            if ch_j > 0.09:
                # Score by vividness weighted by sublinear area so bright shoes/ties beat dull gray
                hc_candidates.append((ch_j * math.sqrt(cnt_j), hc_centers[j]))
        hc_candidates.sort(key=lambda item: -item[0])

    # Reserve up to 1-2 slots for high-chroma accents, fill primary dominant slots first
    reserved_hc = min(2, max(1, n_slots // 2)) if hc_candidates and n_slots >= 2 else 0
    primary_budget = max(0, n_slots - reserved_hc)
    used_dom: set[int] = {body_idx}

    for idx in order:
        if slot_i >= primary_budget:
            break
        if idx in used_dom:
            continue
        if try_add_cluster(centers_lab[idx], min_full_dist=0.055):
            used_dom.add(idx)

    # Fill reserved high-chroma accent slots (only when genuinely distinct in OKLab AB hue)
    hc_added = 0
    for _score, hc_lab in hc_candidates:
        if hc_added >= reserved_hc or slot_i >= n_slots:
            break
        if try_add_cluster(hc_lab, min_full_dist=0.095, min_ab_dist=0.075):
            hc_added += 1

    # Fill any remaining slots with next dominant clusters
    for idx in order:
        if slot_i >= n_slots:
            break
        if idx in used_dom:
            continue
        if try_add_cluster(centers_lab[idx], min_full_dist=0.055):
            used_dom.add(idx)

    # Smoke prop colors (reuses eyeBg for white paper; adds glowing ember & cool smoke gray)
    if smoke_prop:
        colors["ember"] = "#ff6b2b"
        colors["smoke"] = "#cbd5e1"

    # Pick accent color: most vibrant non-neutral color in subject palette
    accent_hex = _pick_accent_color(colors)

    # Map every opaque pixel in logical grid to nearest body palette entry
    body_pal_names = ["body", "hi", "shade", "face"] + extra_names
    body_pal_labs = np.array(
        [rgb_to_oklab(np.array(hex_to_rgb(colors[n]), dtype=np.float32)) for n in body_pal_names],
        dtype=np.float32,
    )

    grid = np.full((H, W), -1, dtype=np.int32)
    lab_img = rgb_to_oklab(rgb)
    flat_m = mask.reshape(-1)
    flat_l = lab_img.reshape(-1, 3)[flat_m]
    d2 = np.sum((flat_l[:, None, :] - body_pal_labs[None, :, :]) ** 2, axis=2)
    grid_flat = np.full(H * W, -1, dtype=np.int32)
    grid_flat[flat_m] = np.argmin(d2, axis=1).astype(np.int32)
    grid = grid_flat.reshape(H, W)

    # 3x3 majority despeckling
    grid = despeckle_grid(grid, mask, passes=2)

    # Determine nearest palette color for hair (used for cheek cleanup & hairTuft)
    hair_lab = rgb_to_oklab(np.array(norm["hair_rgb"], dtype=np.float32))
    hair_pal_idx = int(np.argmin(np.sum((body_pal_labs - hair_lab[None, :]) ** 2, axis=1)))
    hair_col_name = body_pal_names[hair_pal_idx]

    # Clean eye-socket, mouth, and cheek/jawline stray bleed pixels on faceBase
    # so overlaid animated eyes & mouth never clash with noisy photo features or collar bleed!
    face_idx = body_pal_names.index("face")
    _clean_face_zones(grid, mask, norm, face_idx, hair_pal_idx)

    # Directional cel-shading on `"body"` (index 0 -> `"hi"`=1 top-left, `"shade"`=2 bottom-right)
    body_pal_i = 0
    hi_pal_i = 1
    shade_pal_i = 2
    shaded = grid.copy()
    for y in range(H):
        for x in range(W):
            if not mask[y, x] or grid[y, x] != body_pal_i:
                continue
            top_empty = (y == 0) or (not mask[y - 1, x])
            left_empty = (x == 0) or (not mask[y, x - 1])
            bot_empty = (y == H - 1) or (not mask[y + 1, x])
            right_empty = (x == W - 1) or (not mask[y, x + 1])
            if top_empty or left_empty:
                shaded[y, x] = hi_pal_i
            elif bot_empty or right_empty:
                shaded[y, x] = shade_pal_i
    grid = shaded

    return {
        "grid": grid,
        "mask": mask,
        "colors": colors,
        "accent": accent_hex,
        "body_pal_names": body_pal_names,
        "iris_col_name": iris_col_name,
        "hair_col_name": hair_col_name,
    }


def _pick_accent_color(colors: Dict[str, str]) -> str:
    skip = {"ink", "eyeBg", "mouthIn", "pink", "gold", "smoke", "ember"}
    best_hex = colors.get("hi", "#7dd3fc")
    best_score = -1.0
    for name, hx in colors.items():
        if name in skip:
            continue
        lab = rgb_to_oklab(np.array(hex_to_rgb(hx), dtype=np.float32))
        chroma = float(math.hypot(lab[1], lab[2]))
        # Prefer mid-bright saturated subject colors for UI accent
        light_bonus = 1.0 - abs(float(lab[0]) - 0.65)
        score = chroma * 3.0 + light_bonus * 0.25
        if score > best_score:
            best_score = score
            best_hex = hx
    return best_hex


def _clean_face_zones(
    grid: np.ndarray,
    mask: np.ndarray,
    norm: Dict[str, Any],
    face_idx: int,
    hair_idx: int,
) -> None:
    """
    Smoothly fill the eye-socket and mouth zones with clean local face tone strictly inside
    eroded foreground (edt >= 1.0, NEVER touching transparent ear gaps!), and remove stray
    non-head/collar bleed pixels along the cheek & jawline for human modes.
    """
    H, W = mask.shape
    edt = norm.get("edt")
    if edt is None:
        edt = compute_edt_2d(mask)
    fg_safe = mask & (edt >= 1.0)

    cx = norm["head_cx"]
    ey = norm["eye_y"]
    edx = norm["eye_dx"]
    my = norm["mouth_y"]
    head_y0 = norm["head_y0"]
    head_y1 = norm["head_y1"]
    eye_tier = norm.get("eye_tier", "large" if norm.get("use_large_eyes") else "medium")
    erx = 5 if eye_tier == "large" else (4 if eye_tier == "medium" else 3)
    ery = 5 if eye_tier == "large" else (4 if eye_tier == "medium" else 3)

    is_human_mode = norm["mode"] in ("full", "half", "portrait") and not (
        norm["mode"] == "full" and norm.get("already_chibi", False)
    )

    if norm.get("painted_eyes_detected") and norm.get("eye_sockets_mask") is not None and not is_human_mode:
        # For pets/stickers with detected painted eyes: only clean the detected eye sockets
        # strictly inside foreground (edt >= 1.0) so dark masks & fur patterns stay authentic!
        sock_safe = norm["eye_sockets_mask"] & fg_safe
        grid[sock_safe] = face_idx
        # Gently clean small mouth zone strictly inside deep foreground
        mrx = 3 if eye_tier == "compact" else 4
        for y in range(max(head_y0 + 3, my - 1), min(head_y1, my + 4)):
            for x in range(max(0, cx - mrx), min(W, cx + mrx + 1)):
                if mask[y, x] and edt[y, x] >= 1.5:
                    grid[y, x] = face_idx
        return

    # 1. Clean left & right eye sockets strictly inside fg_safe
    for side in (-1, 1):
        ecx = cx + side * edx
        for y in range(max(head_y0 + 2, ey - ery), min(head_y1, ey + ery + 1)):
            for x in range(max(0, ecx - erx), min(W, ecx + erx + 1)):
                if not fg_safe[y, x]:
                    continue
                nx = (x - ecx) / max(erx, 1)
                ny = (y - ey) / max(ery, 1)
                if nx * nx + ny * ny <= 1.05:
                    if y >= ey - 2 or grid[y, x] != hair_idx:
                        grid[y, x] = face_idx

    # 2. Clean mouth zone strictly inside fg_safe
    mrx = 5 if eye_tier == "large" else (4 if eye_tier == "medium" else 3)
    for y in range(max(head_y0 + 3, my - 1), min(head_y1, my + 5)):
        for x in range(max(0, cx - mrx), min(W, cx + mrx + 1)):
            if fg_safe[y, x]:
                grid[y, x] = face_idx

    # 3. For human modes, remove stray collar/jacket/edge-bleed specks on cheeks & jawline
    if is_human_mode:
        head_vals = grid[head_y0 : min(H, head_y1)][mask[head_y0 : min(H, head_y1)]]
        if len(head_vals) > 0:
            counts = Counter(int(v) for v in head_vals.tolist())
            min_legit_head_px = max(6, int(round(0.10 * len(head_vals))))
            allowed_head = {face_idx, hair_idx}
            for pal_i, cnt in counts.items():
                if cnt >= min_legit_head_px:
                    allowed_head.add(pal_i)

            # Snap stray minority colors across the head/hairline/cheeks cleanly to face or hair
            y_band0 = head_y0
            y_band1 = min(H, head_y1)
            snap = grid.copy()
            for y in range(y_band0, y_band1):
                for x in range(W):
                    if not mask[y, x] or int(grid[y, x]) in allowed_head:
                        continue
                    hair_nb = 0
                    face_nb = 0
                    for dy in (-1, 0, 1):
                        ny = y + dy
                        if ny < 0 or ny >= H:
                            continue
                        for dx in (-1, 0, 1):
                            if dy == 0 and dx == 0:
                                continue
                            nx = x + dx
                            if 0 <= nx < W and mask[ny, nx]:
                                nv = int(grid[ny, nx])
                                if nv == hair_idx:
                                    hair_nb += 1
                                elif nv == face_idx:
                                    face_nb += 1
                    snap[y, x] = hair_idx if (hair_nb >= 2 and hair_nb > face_nb) else face_idx
            grid[y_band0:y_band1] = snap[y_band0:y_band1]


# ============================================================================
# 6. Stage 4 — Face Rig, Poses, Eyes, Mouth, Headphones & Motion Synthesis
# ============================================================================


def outline_and_upscale_2x(
    grid: np.ndarray,
    pal_chars: Sequence[str],
    ink_char: str = "k",
) -> List[str]:
    """
    Wrap 1x logical grid (-1 = transparent, >=0 = pal index) with a 1-logical-px
    ink outline on a +2 padded canvas, then upscale 2x2 to virtual pixels!
    """
    H, W = grid.shape
    # Pad by 1 logical px on all 4 sides
    out_h, out_w = H + 2, W + 2
    padded = np.full((out_h, out_w), -1, dtype=np.int32)
    padded[1:-1, 1:-1] = grid

    # Add 4-connected outline (-2 = ink)
    opaque = padded >= 0
    dil = (
        np.pad(opaque, 1, mode="constant", constant_values=False)
    )
    neighbors = dil[:-2, 1:-1] | dil[2:, 1:-1] | dil[1:-1, :-2] | dil[1:-1, 2:]
    outline = neighbors & (~opaque)

    rows: List[str] = []
    for y in range(out_h):
        chars: List[str] = []
        for x in range(out_w):
            v = int(padded[y, x])
            if v >= 0:
                ch = pal_chars[v]
            elif outline[y, x]:
                ch = ink_char
            else:
                ch = "."
            chars.append(ch)
            chars.append(ch)
        row_s = "".join(chars)
        rows.append(row_s)
        rows.append(row_s)
    return rows


def upscale_logical_rows_2x(logical_rows: Sequence[str]) -> List[str]:
    out: List[str] = []
    for r in logical_rows:
        doubled = "".join(ch + ch for ch in r)
        out.append(doubled)
        out.append(doubled)
    return out


def _pad_grid(grid: np.ndarray, pad_l: int, pad_r: int, pad_t: int, pad_b: int) -> np.ndarray:
    H, W = grid.shape
    out = np.full((H + pad_t + pad_b, W + pad_l + pad_r), -1, dtype=np.int32)
    out[pad_t : pad_t + H, pad_l : pad_l + W] = grid
    return out


def _synthesize_body_poses(
    base_grid: np.ndarray,
    norm: Dict[str, Any],
    pal_names: Sequence[str],
) -> Tuple[Dict[str, List[str]], Tuple[int, int], int, int, int, Dict[str, str]]:
    """
    Generate all 8 identical-dimension faceBase poses:
      base, idle2, bounce, happy, sleep, angry, poseWaveA, poseWaveB
    All keep the face aligned to the anchor and the feet planted on the exact same bottom row!
    Returns (frames_dict, virtual_anchor, eye_y_final, mouth_y_final, cranium_top_final, keys).
    """
    # Add small canvas padding (2 left, 2 right, 1 top, 0 bottom) so waving arms & breathing
    # never clip while staying <= 58x47 logical -> +2 outline = 60x49? Wait: max 118x96 virtual!
    # So logical BEFORE outline must be <= 57x46!
    # Our base_grid is 54x46; trim empty columns on left/right first so total width <= 56 logical!
    ys, xs = np.nonzero(base_grid >= 0)
    if len(xs) > 0:
        bx0, bx1 = int(xs.min()), int(xs.max()) + 1
        by0, by1 = int(ys.min()), int(ys.max()) + 1
    else:
        bx0, bx1, by0, by1 = 0, base_grid.shape[1], 0, base_grid.shape[0]

    # Build a snug logical frame with room for animation (3px left/right, 2px top), capped <= 57x46
    content_w = bx1 - bx0
    content_h = by1 - by0
    pad_l = min(3, max(1, (57 - content_w) // 2))
    pad_r = min(3, max(1, 57 - content_w - pad_l))
    pad_t = min(2, max(0, 46 - content_h))
    pad_b = 0

    snug_w = min(57, content_w + pad_l + pad_r)
    snug_h = min(46, content_h + pad_t + pad_b)

    def place_base() -> np.ndarray:
        g = np.full((snug_h, snug_w), -1, dtype=np.int32)
        src = base_grid[by0:by1, bx0:bx1]
        sh = min(src.shape[0], snug_h - pad_t)
        sw = min(src.shape[1], snug_w - pad_l)
        g[snug_h - sh : snug_h, pad_l : pad_l + sw] = src[:sh, :sw]
        return g

    g_base = place_base()
    H, W = g_base.shape

    # Coordinates in snug logical grid
    dx_shift = pad_l - bx0
    dy_shift = (snug_h - (by1 - by0)) - by0

    head_y1 = int(np.clip(norm["head_y1"] + dy_shift, 8, H - 6))
    torso_y0 = int(np.clip(norm["torso_y0"] + dy_shift, head_y1 - 2, H - 5))
    legs_y0 = int(np.clip(norm["legs_y0"] + dy_shift, torso_y0 + 3, H - 3))
    head_cx = int(np.clip(norm["head_cx"] + dx_shift, 4, W - 5))
    eye_y = int(np.clip(norm["eye_y"] + dy_shift, 4, H - 6))

    # Feet rows that MUST remain identical across all poses (bottom 2 logical rows)
    feet_keep_y = max(legs_y0, H - 2)

    def expand_torso_horizontal(src: np.ndarray, y_start: int, y_end: int, delta_x: int) -> np.ndarray:
        out = src.copy()
        for y in range(max(0, y_start), min(feet_keep_y, y_end)):
            row = src[y]
            cols = np.nonzero(row >= 0)[0]
            if len(cols) < 4:
                continue
            l_x, r_x = int(cols[0]), int(cols[-1])
            if delta_x > 0:
                for step in range(1, delta_x + 1):
                    if l_x - step >= 0:
                        out[y, l_x - step] = row[l_x]
                    if r_x + step < W:
                        out[y, r_x + step] = row[r_x]
            elif delta_x < 0:
                for step in range(abs(delta_x)):
                    if l_x + step < r_x - step - 2:
                        out[y, l_x + step] = -1
                        out[y, r_x - step] = -1
        return out

    def lift_top_crest(src: np.ndarray, y_limit: int) -> np.ndarray:
        out = src.copy()
        for x in range(W):
            col_ys = np.nonzero(src[:y_limit, x] >= 0)[0]
            if len(col_ys) > 0:
                top_y = int(col_ys[0])
                if top_y > 0 and abs(x - head_cx) <= 8:
                    out[top_y - 1, x] = src[top_y, x]
        return out

    # 1. idle2: gentle breathing inhale (torso widens +1 px on mid chest, top crest lifts 1 px)
    g_idle2 = expand_torso_horizontal(g_base, torso_y0 + 2, legs_y0, +1)
    g_idle2 = lift_top_crest(g_idle2, max(4, eye_y - 4))

    # 2. bounce: squash & knee bend (mid-lower torso widens +1, top drops 1 px on hair edge)
    g_bounce = expand_torso_horizontal(g_base, torso_y0 + 1, feet_keep_y, +1)
    # Subtle drop on outer shoulder edges
    for y in range(torso_y0, min(feet_keep_y, torso_y0 + 4)):
        cols = np.nonzero(g_bounce[y] >= 0)[0]
        if len(cols) > 6:
            g_bounce[y, cols[0]] = -1
            g_bounce[y, cols[-1]] = -1

    # 3. happy: cheerful lifted arms/sides + perked-up crest (strictly connected to torso!)
    g_happy = lift_top_crest(g_base, max(4, eye_y - 3))
    arm_y0 = max(torso_y0, head_y1)
    arm_y1 = min(feet_keep_y - 1, torso_y0 + 6)
    for y in range(arm_y0, arm_y1):
        cols_cur = np.nonzero(g_base[y] >= 0)[0]
        if len(cols_cur) < 6:
            continue
        l_x, r_x = int(cols_cur[0]), int(cols_cur[-1])
        l_col = int(g_base[y, l_x])
        r_col = int(g_base[y, r_x])
        if l_x - 2 >= 0 and y < torso_y0 + 4:
            g_happy[y, l_x - 1] = l_col
            if y < torso_y0 + 3:
                g_happy[y, l_x - 2] = l_col
        if r_x + 2 < W and y < torso_y0 + 4:
            g_happy[y, r_x + 1] = r_col
            if y < torso_y0 + 3:
                g_happy[y, r_x + 2] = r_col

    # 4. sleep: relaxed tucked shoulders & calmer lower stance
    g_sleep = expand_torso_horizontal(g_base, torso_y0, legs_y0, -1)
    # Soften top crest by 1 px at very peak
    top_ys = np.nonzero(g_sleep >= 0)[0]
    if len(top_ys) > 0:
        t0 = int(top_ys.min())
        if t0 + 3 < eye_y - 3:
            g_sleep[t0, :] = -1

    # 5. angry: tense puffed shoulders & firm stance
    g_angry = expand_torso_horizontal(g_base, torso_y0, torso_y0 + 6, +1)
    for y in range(max(0, torso_y0 - 1), min(feet_keep_y, torso_y0 + 3)):
        cols = np.nonzero(g_base[min(H - 1, y + 1)] >= 0)[0]
        if len(cols) >= 6:
            l_x, r_x = int(cols[0]), int(cols[-1])
            if l_x - 1 >= 0:
                g_angry[y, l_x - 1] = g_base[min(H - 1, y + 1), l_x]
            if r_x + 1 < W:
                g_angry[y, r_x + 1] = g_base[min(H - 1, y + 1), r_x]

    # 6 & 7. poseWaveA / poseWaveB: expressive right-arm wave for custom sequence!
    def draw_wave_pose(lift_px: int, reach_px: int) -> np.ndarray:
        g = g_base.copy()
        # Find right shoulder/arm pixel color
        sh_y = min(feet_keep_y - 2, torso_y0 + 3)
        cols = np.nonzero(g_base[sh_y] >= 0)[0]
        if len(cols) < 4:
            return g
        r_edge = int(cols[-1])
        sleeve_col = int(g_base[sh_y, r_edge])
        hand_col = pal_names.index("face") if "face" in pal_names else sleeve_col
        # Draw raised arm extending up-right from shoulder
        for step in range(1, 5):
            ay = sh_y - lift_px - step // 2
            ax = r_edge + min(reach_px, step)
            for dy in (0, 1):
                for dx in (0, 1):
                    py, px = ay + dy, ax + dx
                    if 0 <= py < feet_keep_y and 0 <= px < W:
                        g[py, px] = hand_col if step >= 3 else sleeve_col
        return g

    g_wave_a = draw_wave_pose(lift_px=2, reach_px=2)
    g_wave_b = draw_wave_pose(lift_px=4, reach_px=3)

    # Guarantee feet row is 100% identical across all 8 poses
    poses_logical = {
        "base": g_base,
        "idle2": g_idle2,
        "bounce": g_bounce,
        "happy": g_happy,
        "sleep": g_sleep,
        "angry": g_angry,
        "poseWaveA": g_wave_a,
        "poseWaveB": g_wave_b,
    }
    for pname, pg in poses_logical.items():
        if pname != "base":
            pg[feet_keep_y:, :] = g_base[feet_keep_y:, :]

    # Build character key palette for faceBase
    pal_chars = list("bhdf123456789abcdefghijklmnopqrstuvwxyz"[: len(pal_names)])
    # Ensure no collision with 'k' (ink) or '.'
    safe_chars: List[str] = []
    pool = "bhdfacelmnopqrtuvwyz1234567890"
    for ch in pool:
        if ch not in ("k", ".", " ") and ch not in safe_chars:
            safe_chars.append(ch)
        if len(safe_chars) >= len(pal_names):
            break

    frames: Dict[str, List[str]] = {}
    for pname, pg in poses_logical.items():
        frames[pname] = outline_and_upscale_2x(pg, safe_chars, ink_char="k")

    # Anchor in virtual coords (remember outline adds +1 logical px -> +2 virtual px!)
    # Place anchor at (head_cx, eye_y + 3) logical -> keeps head/eyes 100% rigid in Animation::draw_body!
    ax_log = head_cx + 1
    ay_log = min(H, eye_y + 3) + 1
    virtual_anchor = (ax_log * 2, ay_log * 2)
    eye_y_final = eye_y + 1
    mouth_y_final = int(np.clip(norm["mouth_y"] + dy_shift, eye_y + 4, H - 2)) + 1
    cranium_top_final = int(np.clip(norm.get("cranium_top_y", norm["head_y0"]) + dy_shift, 0, eye_y)) + 1

    keys = {"k": "ink"}
    for ch, cname in zip(safe_chars, pal_names):
        keys[ch] = cname

    return frames, virtual_anchor, eye_y_final, mouth_y_final, cranium_top_final, keys


def build_eyes_and_pupils(
    eye_tier: str,
    iris_col_name: str,
) -> Tuple[Dict[str, Any], Dict[str, Any]]:
    """
    Build chunky 2x2 eyeL, eyeR (mirror), frontL, explicit asymmetric frontR,
    pupil (S/M/L), and eyes config with mathematically verified pupil boxes.
    Supports 3 tiers scaled proportionally to cranium_w:
      - "compact": 12x14 virtual (6x7 logical)
      - "medium":  16x18 virtual (8x9 logical)
      - "large":   20x24 virtual (10x12 logical)
    """
    if eye_tier == "large":
        # 10x12 logical -> 20x24 virtual, anchor [10, 12]
        eye_open = [
            "..........",
            "..kkkkkk..",
            ".kwwwwwwk.",
            "kwwwwwwwwk",
            "kwwwwwwwwk",
            "kwwwwwwwwk",
            "kwwwwwwwwk",
            "kwwwwwwwwk",
            "kwwwwwwwwk",
            ".kwwwwwwk.",
            "..kkkkkk..",
            "..........",
        ]
        eye_wide = [
            "..kkkkkk..",
            ".kwwwwwwk.",
            "kwwwwwwwwk",
            "kwwwwwwwwk",
            "kwwwwwwwwk",
            "kwwwwwwwwk",
            "kwwwwwwwwk",
            "kwwwwwwwwk",
            "kwwwwwwwwk",
            "kwwwwwwwwk",
            ".kwwwwwwk.",
            "..kkkkkk..",
        ]
        eye_shut = [
            "..........",
            "..........",
            "..........",
            "..........",
            "..........",
            ".k......k.",
            ".kk....kk.",
            "..kkkkkk..",
            "..........",
            "..........",
            "..........",
            "..........",
        ]
        eye_happy = [
            "..........",
            "..........",
            "..........",
            "...kkkk...",
            "..kkkkkk..",
            ".kk....kk.",
            ".k......k.",
            "..........",
            "..........",
            "..........",
            "..........",
            "..........",
        ]
        eye_heart = [
            "..........",
            "..........",
            ".kk....kk.",
            "kHHk..kHHk",
            "kHHHkkHHHk",
            "kHHHHHHHHk",
            ".kHHHHHHk.",
            "..kHHHHk..",
            "...kHHk...",
            "....kk....",
            "..........",
            "..........",
        ]
        eye_star = [
            "..........",
            "....kk....",
            "...kYYk...",
            "...kYYk...",
            "kkkYYYYkkk",
            "kYYYYYYYYk",
            ".kYYYYYYk.",
            "..kYYYYk..",
            ".kYYkkYYk.",
            ".kYk..kYk.",
            ".kk....kk.",
            "..........",
        ]
        eye_glitch = [
            "..........",
            "..kkkkkk..",
            ".kYYwwHHk.",
            "kwwYYwwwwk",
            "kHHwwwwYYk",
            "kwwYYHHwwk",
            "kYYwwwwHHk",
            "kwwHHYYwwk",
            "kYYwwwwHHk",
            ".kwwHHwwk.",
            "..kkkkkk..",
            "..........",
        ]
        eye_spiral = [
            "..........",
            "..kkkkkk..",
            ".kwwwwwwk.",
            "kwwkkkkwwk",
            "kwkwwwwkwk",
            "kwkwkkwkwk",
            "kwkwkwwkwk",
            "kwkwwkkwwk",
            "kwwkwwwwkk",
            ".kwwkkkkk.",
            "..kkkkkk..",
            "..........",
        ]
        eye_sleepy = [
            "..........",
            "..........",
            "..........",
            "..........",
            "..........",
            "..........",
            "kk......kk",
            ".kkk..kkk.",
            "...kkkk...",
            "..........",
            "..........",
            "..........",
        ]

        # Front eyelid overlays (10x12 logical, 'f' = face color, 'k' = ink)
        empty = [".........." for _ in range(12)]
        fl_half = [
            "..........",
            "..ffffff..",
            ".ffffffff.",
            "ffffffffff",
            "ffffffffff",
            "kkkkkkkkkk",
            "..........",
            "..........",
            "..........",
            "..........",
            "..........",
            "..........",
        ]
        fl_angry = [
            "..........",
            "..ffffff..",
            ".ffffffff.",
            "ffffffffff",
            "kkkfffffff",
            "...kkkkfff",
            ".......kkk",
            "..........",
            "..........",
            "..........",
            "..........",
            "..........",
        ]
        fl_sad = [
            "..........",
            "..ffffff..",
            ".ffffffff.",
            "ffffffffff",
            "fffffffkkk",
            "fffkkkk...",
            "kkk.......",
            "..........",
            "..........",
            "..........",
            "..........",
            "..........",
        ]
        fl_bored = [
            "..........",
            "..ffffff..",
            ".ffffffff.",
            "ffffffffff",
            "ffffffffff",
            "ffffffffff",
            "kkkkkkkkkk",
            "..........",
            "..........",
            "..........",
            "..........",
            "..........",
        ]
        fl_think = [
            "..........",
            "..ffffff..",
            ".ffffffff.",
            "ffffffffff",
            "ffffffffff",
            "kkkkkkkkkk",
            "..........",
            "..........",
            "..........",
            "..........",
            "..........",
            "..........",
        ]
        fl_focus = [
            "..........",
            "..ffffff..",
            ".ffffffff.",
            "ffffffkkkk",
            "fkkkkk....",
            "..........",
            "..........",
            "..........",
            "..........",
            ".kkkkkkkk.",
            "..ffffff..",
            "..........",
        ]
        fl_suspicious = [
            "..........",
            "..ffffff..",
            ".ffffffff.",
            "ffffffffff",
            "ffffffffff",
            "kkkkkkkkkk",
            "..........",
            "..........",
            "kkkkkkkkkk",
            ".ffffffff.",
            "..ffffff..",
            "..........",
        ]
        fl_lid30 = [
            "..........",
            "..ffffff..",
            ".ffffffff.",
            "ffffffffff",
            "kkkkkkkkkk",
            "..........",
            "..........",
            "..........",
            "..........",
            "..........",
            "..........",
            "..........",
        ]

        # Pupil (10x10 virtual, anchor [5, 5])
        pupil_frames = {
            "S": upscale_logical_rows_2x([
                ".....",
                ".....",
                "..ao.",
                "..oo.",
                ".....",
            ]),
            "M": upscale_logical_rows_2x([
                ".....",
                ".aoo.",
                ".ooo.",
                ".ooo.",
                ".....",
            ]),
            "L": upscale_logical_rows_2x([
                ".aoo.",
                "aoooo",
                "ooooo",
                "ooooo",
                ".ooo.",
            ]),
        }
        pupil_anchor = [5, 5]
        eye_anchor = [10, 12]
        eye_w = 20

        # Pupil L spans [-5..+4] in x and y relative to center (lx, ly).
        # Sclera interior in open eye: x in [2..17] for y in [6..17].
        # So lx in [7..13] -> [2..17], ly in [11..13] -> [6..17]! Zero overflow!
        boxes = {
            "open": [7, 11, 13, 13],
            "wide": [7, 9, 13, 15],
            "half": [7, 12, 13, 13],
            "angry": [7, 12, 13, 13],
            "sad": [7, 12, 13, 13],
            "bored": [7, 12, 13, 13],
            "think": [7, 12, 13, 13],
            "focus": [7, 12, 13, 12],
            "suspicious": [7, 12, 13, 12],
            "lid30": [7, 11, 13, 13],
        }
    elif eye_tier == "medium":
        # Medium 8x9 logical -> 16x18 virtual, anchor [8, 9]
        eye_open = [
            "..kkkk..",
            ".kwwwwk.",
            "kwwwwwwk",
            "kwwwwwwk",
            "kwwwwwwk",
            "kwwwwwwk",
            "kwwwwwwk",
            ".kwwwwk.",
            "..kkkk..",
        ]
        eye_wide = [
            ".kkkkkk.",
            "kwwwwwwk",
            "kwwwwwwk",
            "kwwwwwwk",
            "kwwwwwwk",
            "kwwwwwwk",
            "kwwwwwwk",
            "kwwwwwwk",
            ".kkkkkk.",
        ]
        eye_shut = [
            "........",
            "........",
            "........",
            "........",
            "k......k",
            ".kk..kk.",
            "..kkkk..",
            "........",
            "........",
        ]
        eye_happy = [
            "........",
            "........",
            "..kkkk..",
            ".kk..kk.",
            "kk....kk",
            "........",
            "........",
            "........",
            "........",
        ]
        eye_heart = [
            "........",
            ".kk..kk.",
            "kHHkkHHk",
            "kHHHHHHk",
            "kHHHHHHk",
            ".kHHHHk.",
            "..kHHk..",
            "...kk...",
            "........",
        ]
        eye_star = [
            "...kk...",
            "..kYYk..",
            "kkYYYYkk",
            "kYYYYYYk",
            ".kYYYYk.",
            ".kYkkYk.",
            "kYk..kYk",
            "kk....kk",
            "........",
        ]
        eye_glitch = [
            "..kkkk..",
            ".kYwwHk.",
            "kwYYwwwk",
            "kHwwwYYk",
            "kwYYHwwk",
            "kYwwwHHk",
            "kwHHYwwk",
            ".kwHHwk.",
            "..kkkk..",
        ]
        eye_spiral = [
            "..kkkk..",
            ".kwwwwk.",
            "kwkkkkwk",
            "kwwwwwkw",
            "kwkwwkkw",
            "kwkwkwkw",
            "kwwkkwwk",
            ".kwwwwk.",
            "..kkkk..",
        ]
        eye_sleepy = [
            "........",
            "........",
            "........",
            "........",
            "........",
            "kk....kk",
            ".kk..kk.",
            "..kkkk..",
            "........",
        ]

        empty = ["........" for _ in range(9)]
        fl_half = [
            "..ffff..",
            ".ffffff.",
            "ffffffff",
            "ffffffff",
            "kkkkkkkk",
            "........",
            "........",
            "........",
            "........",
        ]
        fl_angry = [
            "..ffff..",
            ".ffffff.",
            "ffffffff",
            "kkffffff",
            "..kkkfff",
            ".....kkk",
            "........",
            "........",
            "........",
        ]
        fl_sad = [
            "..ffff..",
            ".ffffff.",
            "ffffffff",
            "ffffffkk",
            "fffkkk..",
            "kkk.....",
            "........",
            "........",
            "........",
        ]
        fl_bored = [
            "..ffff..",
            ".ffffff.",
            "ffffffff",
            "ffffffff",
            "ffffffff",
            "kkkkkkkk",
            "........",
            "........",
            "........",
        ]
        fl_think = [
            "..ffff..",
            ".ffffff.",
            "ffffffff",
            "ffffffff",
            "kkkkkkkk",
            "........",
            "........",
            "........",
            "........",
        ]
        fl_focus = [
            "..ffff..",
            ".ffffff.",
            "ffffkkkk",
            "kkkk....",
            "........",
            "........",
            "........",
            ".kkkkkk.",
            "..ffff..",
        ]
        fl_suspicious = [
            "..ffff..",
            ".ffffff.",
            "ffffffff",
            "kkkkkkkk",
            "........",
            "........",
            "kkkkkkkk",
            ".ffffff.",
            "..ffff..",
        ]
        fl_lid30 = [
            "..ffff..",
            ".ffffff.",
            "ffffffff",
            "kkkkkkkk",
            "........",
            "........",
            "........",
            "........",
            "........",
        ]

        # Pupil (8x8 virtual, anchor [4, 4])
        pupil_frames = {
            "S": upscale_logical_rows_2x([
                "....",
                ".ao.",
                ".oo.",
                "....",
            ]),
            "M": upscale_logical_rows_2x([
                "....",
                "aoo.",
                "ooo.",
                "ooo.",
            ]),
            "L": upscale_logical_rows_2x([
                ".ao.",
                "aooo",
                "oooo",
                ".oo.",
            ]),
        }
        pupil_anchor = [4, 4]
        eye_anchor = [8, 9]
        eye_w = 16

        # Pupil L spans [-4..+3] in x and y relative to (lx, ly).
        # Sclera interior in open eye: x in [2..13] for y in [4..13].
        # So lx in [6..10] -> [2..13], ly in [8..10] -> [4..13]! Zero overflow!
        boxes = {
            "open": [6, 8, 10, 10],
            "wide": [6, 6, 10, 12],
            "half": [6, 9, 10, 10],
            "angry": [6, 9, 10, 10],
            "sad": [6, 9, 10, 10],
            "bored": [6, 9, 10, 10],
            "think": [6, 9, 10, 10],
            "focus": [6, 9, 10, 9],
            "suspicious": [6, 9, 10, 9],
            "lid30": [6, 8, 10, 10],
        }
    else:
        # Compact 6x7 logical -> 12x14 virtual, anchor [6, 7]
        eye_open = [
            "......",
            ".kkkk.",
            "kwwwwk",
            "kwwwwk",
            "kwwwwk",
            "kwwwwk",
            ".kkkk.",
        ]
        eye_wide = [
            ".kkkk.",
            "kwwwwk",
            "kwwwwk",
            "kwwwwk",
            "kwwwwk",
            "kwwwwk",
            ".kkkk.",
        ]
        eye_shut = [
            "......",
            "......",
            "......",
            "k....k",
            ".kkkk.",
            "......",
            "......",
        ]
        eye_happy = [
            "......",
            "......",
            "..kk..",
            ".k..k.",
            "k....k",
            "......",
            "......",
        ]
        eye_heart = [
            "......",
            ".k..k.",
            "kHkkHk",
            "kHHHHk",
            ".kHHk.",
            "..kk..",
            "......",
        ]
        eye_star = [
            "..kk..",
            ".kYYk.",
            "kYYYYk",
            ".kYYk.",
            "kYkkYk",
            "k....k",
            "......",
        ]
        eye_glitch = [
            "......",
            ".kkkk.",
            "kYwHwk",
            "kwYYwk",
            "kHwwYk",
            "kwHHwk",
            ".kkkk.",
        ]
        eye_spiral = [
            "......",
            ".kkkk.",
            "kwkkwk",
            "kwwwkw",
            "kwkwkw",
            "kwwkwk",
            ".kkkk.",
        ]
        eye_sleepy = [
            "......",
            "......",
            "......",
            "......",
            "k....k",
            ".kkkk.",
            "......",
        ]

        empty = ["......" for _ in range(7)]
        fl_half = [
            "......",
            ".ffff.",
            "ffffff",
            "kkkkkk",
            "......",
            "......",
            "......",
        ]
        fl_angry = [
            "......",
            ".ffff.",
            "kkffff",
            "..kkff",
            "....kk",
            "......",
            "......",
        ]
        fl_sad = [
            "......",
            ".ffff.",
            "ffffkk",
            "ffkk..",
            "kk....",
            "......",
            "......",
        ]
        fl_bored = [
            "......",
            ".ffff.",
            "ffffff",
            "ffffff",
            "kkkkkk",
            "......",
            "......",
        ]
        fl_think = [
            "......",
            ".ffff.",
            "ffffff",
            "kkkkkk",
            "......",
            "......",
            "......",
        ]
        fl_focus = [
            "......",
            ".ffff.",
            "ffkkkk",
            "......",
            "......",
            "kkkkkk",
            ".ffff.",
        ]
        fl_suspicious = [
            "......",
            ".ffff.",
            "ffffff",
            "kkkkkk",
            "......",
            "kkkkkk",
            ".ffff.",
        ]
        fl_lid30 = [
            "......",
            ".ffff.",
            "kkkkkk",
            "......",
            "......",
            "......",
            "......",
        ]

        # Compact pupil (6x6 virtual, anchor [3, 3])
        pupil_frames = {
            "S": [
                "......",
                "......",
                "..ao..",
                "..oo..",
                "......",
                "......",
            ],
            "M": [
                "......",
                ".aaoo.",
                ".aaoo.",
                ".oooo.",
                ".oooo.",
                "......",
            ],
            "L": [
                ".aaoo.",
                "aaoooo",
                "oooooo",
                "oooooo",
                "oooooo",
                ".oooo.",
            ],
        }
        pupil_anchor = [3, 3]
        eye_anchor = [6, 7]
        eye_w = 12

        # Pupil L spans [-3..+2] in x and y relative to (lx, ly).
        # Sclera interior in open eye: x in [2..9] for y in [4..11]; wide: y in [2..11].
        # So lx in [5..7] -> [2..9], ly in [7..9] -> [4..11]! Zero overflow!
        boxes = {
            "open": [5, 7, 7, 9],
            "wide": [5, 5, 7, 9],
            "half": [5, 8, 7, 9],
            "angry": [5, 8, 7, 9],
            "sad": [5, 8, 7, 9],
            "bored": [5, 8, 7, 9],
            "think": [5, 8, 7, 9],
            "focus": [5, 8, 7, 8],
            "suspicious": [5, 8, 7, 8],
            "lid30": [5, 7, 7, 9],
        }

    # Assemble all 17 eyeL frames
    eye_l_logical = {
        "open": eye_open,
        "wide": eye_wide,
        "half": eye_open,
        "angry": eye_open,
        "sad": eye_open,
        "bored": eye_open,
        "think": eye_open,
        "focus": eye_open,
        "suspicious": eye_open,
        "lid30": eye_open,
        "shut": eye_shut,
        "happy": eye_happy,
        "heart": eye_heart,
        "star": eye_star,
        "glitch": eye_glitch,
        "spiral": eye_spiral,
        "sleepy": eye_sleepy,
    }
    eye_l_frames = {k: upscale_logical_rows_2x(v) for k, v in eye_l_logical.items()}

    # Assemble all 17 frontL frames
    front_l_logical = {
        "open": empty,
        "wide": empty,
        "half": fl_half,
        "angry": fl_angry,
        "sad": fl_sad,
        "bored": fl_bored,
        "think": fl_think,
        "focus": fl_focus,
        "suspicious": fl_suspicious,
        "lid30": fl_lid30,
        "shut": empty,
        "happy": empty,
        "heart": empty,
        "star": empty,
        "glitch": empty,
        "spiral": empty,
        "sleepy": empty,
    }
    front_l_frames = {k: upscale_logical_rows_2x(v) for k, v in front_l_logical.items()}

    # Explicit frontR: horizontally mirrored rows + mirrored anchor x, EXCEPT "think" is transparent!
    front_r_frames: Dict[str, List[str]] = {}
    for k, rows in front_l_frames.items():
        if k == "think":
            front_r_frames[k] = upscale_logical_rows_2x(empty)
        else:
            front_r_frames[k] = [r[::-1] for r in rows]

    sprites = {
        "eyeL": {
            "keys": {"k": "ink", "w": "eyeBg", "H": "pink", "Y": "gold"},
            "anchor": eye_anchor,
            "frames": eye_l_frames,
        },
        "eyeR": {"mirror": "eyeL"},
        "frontL": {
            "keys": {"f": "face", "k": "ink"},
            "anchor": eye_anchor,
            "frames": front_l_frames,
        },
        "frontR": {
            "keys": {"f": "face", "k": "ink"},
            "anchor": [eye_w - 1 - eye_anchor[0], eye_anchor[1]],
            "frames": front_r_frames,
        },
        "pupil": {
            "keys": {"a": "eyeBg", "o": iris_col_name},
            "anchor": pupil_anchor,
            "frames": pupil_frames,
        },
    }

    eyes_frames_cfg: Dict[str, Any] = {}
    for fname in EYE_FRAMES_17:
        if fname in boxes:
            eyes_frames_cfg[fname] = {"pupil": "auto", "box": boxes[fname]}
        else:
            eyes_frames_cfg[fname] = {"pupil": None}

    eyes_cfg = {
        "sprites": {
            "eyeL": "eyeL",
            "eyeR": "eyeR",
            "pupilL": "pupil",
            "pupilR": "pupil",
            "frontL": "frontL",
            "frontR": "frontR",
        },
        "converge": 1,
        "pupils": ["S", "M", "L"],
        "pupilDefault": "M",
        "frames": eyes_frames_cfg,
    }

    return sprites, eyes_cfg


def build_mouth_sprite(eye_tier: str) -> Dict[str, Any]:
    """Build all 15 visibly distinct chunky 2x2 mouth frames across 3 proportional tiers."""
    if eye_tier == "large":
        logical: Dict[str, List[str]] = {
            "neutral": [
                "..........",
                "...kkkk...",
                "..k....k..",
                "..........",
                "..........",
                "..........",
            ],
            "happy": [
                ".k......k.",
                ".kk....kk.",
                "..kkkkkk..",
                "..........",
                "..........",
                "..........",
            ],
            "grin": [
                ".kkkkkkkk.",
                ".kwwwwwwk.",
                ".keeeeeek.",
                "..keette..",
                "...kkkk...",
                "..........",
            ],
            "o": [
                "...kkkk...",
                "..keeeek..",
                "..keeeek..",
                "..keeeek..",
                "...kkkk...",
                "..........",
            ],
            "frown": [
                "..........",
                "...kkkk...",
                "..k....k..",
                ".k......k.",
                "..........",
                "..........",
            ],
            "sad": [
                "..........",
                "..kkkkkk..",
                ".k......k.",
                ".k......k.",
                "..........",
                "..........",
            ],
            "flat": [
                "..........",
                "..kkkkkk..",
                "..........",
                "..........",
                "..........",
                "..........",
            ],
            "hmm": [
                "..........",
                ".....kkk..",
                "..kkkk....",
                "..........",
                "..........",
                "..........",
            ],
            "whistle": [
                ".....kk...",
                "....keek..",
                ".....kk...",
                "..........",
                "..........",
                "..........",
            ],
            "dizzy": [
                ".kk..kk...",
                "k..kk..kk.",
                "....kttk..",
                ".....kk...",
                "..........",
                "..........",
            ],
            "yawn": [
                "..kkkkkk..",
                ".keeeeeek.",
                ".keeeeeek.",
                ".keetteek.",
                ".kettttek.",
                "..kkkkkk..",
            ],
            "asleep": [
                "..........",
                "...k..k...",
                "....kk....",
                "..........",
                "..........",
                "..........",
            ],
            "talkA": [
                "..kkkkkk..",
                ".keeeeeek.",
                ".keetteek.",
                "..kkkkkk..",
                "..........",
                "..........",
            ],
            "talkB": [
                "..........",
                "...kkkk...",
                "..keeeek..",
                "...kkkk...",
                "..........",
                "..........",
            ],
            "small": [
                "..........",
                "...kkkk...",
                "..........",
                "..........",
                "..........",
                "..........",
            ],
        }
        anchor = [10, 0]
    elif eye_tier == "medium":
        logical = {
            "neutral": [
                "........",
                "..kkkk..",
                "........",
                "........",
                "........",
                "........",
            ],
            "happy": [
                ".k....k.",
                ".kk..kk.",
                "..kkkk..",
                "........",
                "........",
                "........",
            ],
            "grin": [
                ".kkkkkk.",
                ".kwwwwk.",
                ".keeeek.",
                "..kttk..",
                "...kk...",
                "........",
            ],
            "o": [
                "..kkkk..",
                ".keeeek.",
                ".keeeek.",
                "..kkkk..",
                "........",
                "........",
            ],
            "frown": [
                "........",
                "..kkkk..",
                ".k....k.",
                "k......k",
                "........",
                "........",
            ],
            "sad": [
                "........",
                ".kkkkkk.",
                "k......k",
                "k......k",
                "........",
                "........",
            ],
            "flat": [
                "........",
                ".kkkkkk.",
                "........",
                "........",
                "........",
                "........",
            ],
            "hmm": [
                "........",
                "....kkk.",
                ".kkk....",
                "........",
                "........",
                "........",
            ],
            "whistle": [
                "....kk..",
                "...keek.",
                "....kk..",
                "........",
                "........",
                "........",
            ],
            "dizzy": [
                "kk..kk..",
                "..kk..kk",
                "...kttk.",
                "....kk..",
                "........",
                "........",
            ],
            "yawn": [
                ".kkkkkk.",
                "keeeeeek",
                "keeeeeek",
                "keetteek",
                "kettttek",
                ".kkkkkk.",
            ],
            "asleep": [
                "........",
                "..k..k..",
                "...kk...",
                "........",
                "........",
                "........",
            ],
            "talkA": [
                ".kkkkkk.",
                "keeeeeek",
                "keetteek",
                ".kkkkkk.",
                "........",
                "........",
            ],
            "talkB": [
                "........",
                "..kkkk..",
                ".keeeek.",
                "..kkkk..",
                "........",
                "........",
            ],
            "small": [
                "........",
                "...kk...",
                "........",
                "........",
                "........",
                "........",
            ],
        }
        anchor = [8, 0]
    else:
        # Compact 6x5 logical -> 12x10 virtual, anchor [6, 0]
        logical = {
            "neutral": [
                "......",
                ".kkkk.",
                "......",
                "......",
                "......",
            ],
            "happy": [
                "k....k",
                ".kkkk.",
                "......",
                "......",
                "......",
            ],
            "grin": [
                "kkkkkk",
                "kwwwwk",
                "keeeek",
                ".kttk.",
                "..kk..",
            ],
            "o": [
                ".kkkk.",
                "keeeek",
                "keeeek",
                ".kkkk.",
                "......",
            ],
            "frown": [
                "......",
                ".kkkk.",
                "k....k",
                "......",
                "......",
            ],
            "sad": [
                "......",
                "kkkkkk",
                "k....k",
                "k....k",
                "......",
            ],
            "flat": [
                "......",
                "kkkkkk",
                "......",
                "......",
                "......",
            ],
            "hmm": [
                "......",
                "...kkk",
                ".kkk..",
                "......",
                "......",
            ],
            "whistle": [
                "...kk.",
                "..keek",
                "...kk.",
                "......",
                "......",
            ],
            "dizzy": [
                "kk..kk",
                "..kk..",
                "..kttk",
                "...kk.",
                "......",
            ],
            "yawn": [
                ".kkkk.",
                "keeeek",
                "keetek",
                "kettkk",
                ".kkkk.",
            ],
            "asleep": [
                "......",
                ".k..k.",
                "..kk..",
                "......",
                "......",
            ],
            "talkA": [
                "kkkkkk",
                "keeeek",
                "keetek",
                ".kkkk.",
                "......",
            ],
            "talkB": [
                "......",
                ".kkkk.",
                "keeeek",
                ".kkkk.",
                "......",
            ],
            "small": [
                "......",
                "..kk..",
                "......",
                "......",
                "......",
            ],
        }
        anchor = [6, 0]

    return {
        "keys": {"k": "ink", "e": "mouthIn", "t": "pink", "w": "eyeBg"},
        "anchor": anchor,
        "frames": {k: upscale_logical_rows_2x(v) for k, v in logical.items()},
    }


def build_headphones_sprite(
    base_frame_rows: Sequence[str],
    fb_anchor: Tuple[int, int],
    eye_offset_y: int,
    cranium_top_virtual_y: Optional[int] = None,
) -> Dict[str, Any]:
    """Build a chunky 2x2 fitted headphones 'on' sprite hugging head width & cranium crown."""
    fh = len(base_frame_rows)
    fw = len(base_frame_rows[0]) if fh else 0
    ax, ay = fb_anchor

    # Measure skull crown top (cranium_top_y between tall ears!) and ear-level head span
    eye_row = int(np.clip(ay + eye_offset_y, 0, fh - 1))
    top_y = fh - 1
    for y in range(fh):
        if any(ch != "." for ch in base_frame_rows[y]):
            top_y = y
            break
    crown_y = int(np.clip(cranium_top_virtual_y, top_y, max(top_y, eye_row - 4))) if cranium_top_virtual_y is not None else top_y

    head_left, head_right = ax - 24, ax + 24
    l_list, r_list = [], []
    for y in range(max(0, eye_row - 6), min(fh, eye_row + 6)):
        xs = [x for x, ch in enumerate(base_frame_rows[y]) if ch != "."]
        if xs:
            l_list.append(xs[0])
            r_list.append(xs[-1])
    if l_list:
        head_left = int(round(sum(l_list) / len(l_list)))
        head_right = int(round(sum(r_list) / len(r_list)))

    # Work on 1x logical grid then upscale 2x2
    half_span_log = max(10, min(28, int(round((head_right - head_left) / 4.0)) + 2))
    band_above_eye_log = max(7, min(22, int(round((eye_row - crown_y) / 2.0)) + 3))
    cup_half_h = 4

    lw = (half_span_log + 4) * 2
    lh = band_above_eye_log + cup_half_h + 4
    lcx = lw // 2
    cup_cy = band_above_eye_log + 1

    grid = [["." for _ in range(lw)] for _ in range(lh)]

    def put(y: int, x: int, ch: str) -> None:
        if 0 <= y < lh and 0 <= x < lw:
            grid[y][x] = ch

    # Draw arch band from left cup to right cup over head top
    arch_rx = half_span_log + 1
    arch_ry = max(5, band_above_eye_log - 1)
    for deg in range(0, 181, 3):
        rad = math.radians(deg)
        bx = int(round(lcx - math.cos(rad) * arch_rx))
        by = int(round(cup_cy - math.sin(rad) * arch_ry))
        put(by, bx, "c")
        put(by - 1, bx, "k")
        put(by + 1, bx, "k")
        put(by, bx - 1, "c")
        put(by, bx + 1, "c")

    # Outline & clean headband top
    for x in range(lcx - arch_rx, lcx + arch_rx + 1):
        ys = [y for y in range(cup_cy) if grid[y][x] == "c"]
        if ys:
            y0, y1 = min(ys), max(ys)
            put(y0 - 1, x, "k")
            put(y1 + 1, x, "k")

    # Draw chunky padded earcups on left and right
    for side in (-1, 1):
        cx_cup = lcx + side * (half_span_log + 1)
        for dy in range(-cup_half_h, cup_half_h + 1):
            for dx in range(-2, 3):
                y = cup_cy + dy
                x = cx_cup + dx
                is_border = abs(dy) == cup_half_h or abs(dx) == 2
                if abs(dy) == cup_half_h and abs(dx) == 2:
                    continue
                if is_border:
                    put(y, x, "k")
                elif dx == -1:
                    put(y, x, "h")
                elif dx == 1:
                    put(y, x, "d")
                else:
                    put(y, x, "c")

    hp_rows = upscale_logical_rows_2x(["".join(r) for r in grid])
    # Anchor so drawn at (cx, cy), earcup center lands at (cx, cy + eye_offset_y)
    hp_anchor_x = lcx * 2
    hp_anchor_y = cup_cy * 2 - eye_offset_y
    return {
        "keys": {"k": "ink", "c": "body", "h": "hi", "d": "shade"},
        "anchor": [hp_anchor_x, hp_anchor_y],
        "frames": {"on": hp_rows},
    }


def build_motion_and_parts(
    mode: str,
    base_frame_rows: Sequence[str],
    fb_anchor: Tuple[int, int],
    mouth_offset: Tuple[int, int],
    hair_col_name: str,
    smoke_prop: bool,
    cranium_top_virtual_y: Optional[int] = None,
    has_ear_gap: bool = False,
) -> Tuple[Dict[str, Any], Dict[str, Any]]:
    """
    Build animated movable part sprites + complete motion profile with:
    - style, personality, energy, elasticity, gravity, breathing
    - parts (<= 16): hairTuft / tail / glint, PLUS cig+ember+smoke0/1/2 if --smoke-prop
    - idleGestures (>= 6), sequences, and ALL 36 non-idle reactions!
    """
    fh = len(base_frame_rows)
    fw = len(base_frame_rows[0]) if fh else 0
    ax, ay = fb_anchor

    # Find top/left/right silhouette bounds relative to anchor
    min_y, max_y, min_x, max_x = fh, 0, fw, 0
    for y, row in enumerate(base_frame_rows):
        for x, ch in enumerate(row):
            if ch != ".":
                if y < min_y:
                    min_y = y
                if y > max_y:
                    max_y = y
                if x < min_x:
                    min_x = x
                if x > max_x:
                    max_x = x

    rel_top = min_y - ay
    rel_crown = (max(min_y, cranium_top_virtual_y) if cranium_top_virtual_y is not None else min_y) - ay
    rel_right = max_x - ax
    rel_bottom = max_y - ay

    part_sprites: Dict[str, Any] = {}
    parts: List[Dict[str, Any]] = []

    if mode in ("full", "half", "portrait") and not has_ear_gap:
        # Expressive bobbing hair tuft / ahoge anchored on the cranium crown
        part_sprites["hairTuft"] = {
            "keys": {"k": "ink", "h": hair_col_name, "i": "hi"},
            "anchor": [4, 10],
            "frames": {
                "base": upscale_logical_rows_2x([
                    "...kk.",
                    "..khhk",
                    ".khhik",
                    ".khhk.",
                    "..kk..",
                ])
            },
        }
        parts.append({
            "sprite": "hairTuft",
            "pivot": [4, 8],
            "offset": [2, int(np.clip(rel_crown + 2, -85, 85))],
            "layer": "front",
            "motion": "rotate",
            "amplitude": 14,
            "periodMs": 2200,
            "phase": 15,
        })
    elif mode == "pet" or has_ear_gap:
        # Wagging tail behind body
        part_sprites["tail"] = {
            "keys": {"k": "ink", "b": "body", "h": "hi"},
            "anchor": [2, 10],
            "frames": {
                "base": upscale_logical_rows_2x([
                    "...kk.",
                    "..khhk",
                    ".kbbk.",
                    "kbbk..",
                    "kkk...",
                ])
            },
        }
        parts.append({
            "sprite": "tail",
            "pivot": [2, 8],
            "offset": [int(np.clip(rel_right - 4, -85, 85)), int(np.clip(rel_bottom - 14, -85, 85))],
            "layer": "behind",
            "motion": "wave",
            "amplitude": 6,
            "periodMs": 1700,
            "phase": 20,
        })
    else:
        # Subtle sparkle glint for object skins
        part_sprites["glint"] = {
            "keys": {"w": "eyeBg", "y": "gold"},
            "anchor": [4, 4],
            "frames": {
                "base": upscale_logical_rows_2x([
                    "..w..",
                    ".wyw.",
                    "wyyyw",
                    ".wyw.",
                    "..w..",
                ])
            },
        }
        parts.append({
            "sprite": "glint",
            "pivot": [4, 4],
            "offset": [int(np.clip(rel_right - 6, -85, 85)), int(np.clip(rel_top + 6, -85, 85))],
            "layer": "front",
            "motion": "pulse",
            "amplitude": 8,
            "periodMs": 2400,
            "phase": 0,
        })

    # Optional --smoke-prop: animated cig, pulsing ember, and 3 rising smoke wisps!
    if smoke_prop:
        mx, my = mouth_offset
        cig_ox = int(np.clip(mx + 6, -85, 85))
        cig_oy = int(np.clip(my + 4, -85, 85))
        tip_ox = int(np.clip(cig_ox + 12, -85, 85))
        tip_oy = int(np.clip(cig_oy + 2, -85, 85))

        part_sprites["cig"] = {
            "keys": {"k": "ink", "w": "eyeBg", "y": "gold"},
            "anchor": [2, 4],
            "frames": {
                "base": upscale_logical_rows_2x([
                    "kkkkkkkk",
                    "kyywwwwk",
                    "kkkkkkkk",
                ])
            },
        }
        part_sprites["ember"] = {
            "keys": {"e": "ember", "y": "gold"},
            "anchor": [2, 2],
            "frames": {
                "base": upscale_logical_rows_2x([
                    "ey",
                    "ee",
                ])
            },
        }
        part_sprites["smoke0"] = {
            "keys": {"s": "smoke", "w": "eyeBg"},
            "anchor": [4, 4],
            "frames": {
                "base": upscale_logical_rows_2x([
                    ".sw.",
                    "swws",
                    ".ss.",
                ])
            },
        }
        part_sprites["smoke1"] = {
            "keys": {"s": "smoke", "w": "eyeBg"},
            "anchor": [4, 4],
            "frames": {
                "base": upscale_logical_rows_2x([
                    "..ss.",
                    ".swws",
                    "ss...",
                ])
            },
        }
        part_sprites["smoke2"] = {
            "keys": {"s": "smoke"},
            "anchor": [4, 4],
            "frames": {
                "base": upscale_logical_rows_2x([
                    ".ss.",
                    "ssss",
                    ".ss.",
                ])
            },
        }

        parts.extend([
            {
                "sprite": "cig",
                "pivot": [2, 3],
                "offset": [cig_ox, cig_oy],
                "layer": "front",
                "motion": "rotate",
                "amplitude": 5,
                "periodMs": 2600,
                "phase": 0,
            },
            {
                "sprite": "ember",
                "pivot": [2, 2],
                "offset": [tip_ox, tip_oy],
                "layer": "front",
                "motion": "pulse",
                "amplitude": 12,
                "periodMs": 1250,
                "phase": 0,
            },
            {
                "sprite": "smoke0",
                "pivot": [4, 4],
                "offset": [int(np.clip(tip_ox + 2, -85, 85)), int(np.clip(tip_oy - 8, -85, 85))],
                "layer": "front",
                "motion": "lift",
                "amplitude": 6,
                "periodMs": 2100,
                "phase": 0,
            },
            {
                "sprite": "smoke1",
                "pivot": [4, 4],
                "offset": [int(np.clip(tip_ox + 5, -85, 85)), int(np.clip(tip_oy - 16, -85, 85))],
                "layer": "front",
                "motion": "wave",
                "amplitude": 5,
                "periodMs": 2600,
                "phase": 120,
            },
            {
                "sprite": "smoke2",
                "pivot": [4, 4],
                "offset": [int(np.clip(tip_ox + 3, -85, 85)), int(np.clip(tip_oy - 24, -85, 85))],
                "layer": "front",
                "motion": "lift",
                "amplitude": 7,
                "periodMs": 3100,
                "phase": 240,
            },
        ])

    is_rigid = mode == "object"
    style = "rigid" if is_rigid else ("bouncy" if mode == "pet" else "organic")
    personality = "calm" if is_rigid else ("energetic" if mode == "pet" else "playful")

    sequences = {
        "friendlyWave": {
            "frames": ["base", "poseWaveA", "poseWaveB", "poseWaveA", "happy", "base"],
            "frameMs": 150,
            "repeats": 2,
            "transitionMs": 180,
        }
    }

    if is_rigid:
        # Respect hard-body guideline: avoid moves that bend bottom edge
        idle_gestures = ["nod", "sway", "peek", "glow", "lean", "listen", "friendlyWave"]
        reactions = {
            "typing": ["nod"],
            "music": ["sway", "pulse"],
            "petting": ["glow"],
            "drag": ["stretch"],
            "throw": ["spin"],
            "landing": ["squash"],
            "cpu": ["heat"],
            "video": ["listen"],
            "call": ["listen"],
            "inactive": ["dim"],
            "return": ["friendlyWave"],
            "achievement": ["spark", "glow"],
            "reminder": ["nod"],
            "gaming": ["pulse"],
            "reading": ["lean"],
            "coding": ["scan"],
            "switch": ["peek"],
            "notification": ["blinkLight"],
            "files": ["reach"],
            "clean": ["shake"],
            "edge": ["peek"],
            "joy": ["glow", "spark", "friendlyWave"],
            "surprise": ["bounce", "peek", "spin"],
            "sleep": ["dim", "freeze"],
            "wake": ["stretch", "nod"],
            "walk": ["wobble"],
            "coffee": ["bow"],
            "butterfly": ["listen"],
            "juggle": ["sway"],
            "hello": ["friendlyWave"],
            "nap": ["dim"],
            "fish": ["nod"],
            "draw": ["lean"],
            "plane": ["peek"],
            "celebrate": ["spark"],
            "rare": ["friendlyWave", "spark", "glow"],
        }
    else:
        idle_gestures = ["nod", "sway", "peek", "stretch", "listen", "wave", "friendlyWave"]
        reactions = {
            "typing": ["step", "nod"],
            "music": ["dance", "sway"],
            "petting": ["hug", "heart"],
            "drag": ["stretch"],
            "throw": ["flutter"],
            "landing": ["spring", "squash"],
            "cpu": ["sweat"],
            "video": ["tuck"],
            "call": ["listen"],
            "inactive": ["yawn"],
            "return": ["friendlyWave"],
            "achievement": ["glow", "spark"],
            "reminder": ["nod"],
            "gaming": ["step"],
            "reading": ["bow"],
            "coding": ["lean"],
            "switch": ["peek"],
            "notification": ["listen"],
            "files": ["reach"],
            "clean": ["step"],
            "edge": ["peek"],
            "joy": ["dance", "friendlyWave", "bounce"],
            "surprise": ["spring", "peek", "bounce"],
            "sleep": ["yawn", "tuck"],
            "wake": ["stretch", "nod"],
            "walk": ["step"],
            "coffee": ["bow"],
            "butterfly": ["reach"],
            "juggle": ["sway"],
            "hello": ["friendlyWave"],
            "nap": ["sink"],
            "fish": ["nod"],
            "draw": ["lean"],
            "plane": ["peek"],
            "celebrate": ["dance", "glow"],
            "rare": ["friendlyWave", "salute", "bounce"],
        }

    motion_profile = {
        "style": style,
        "personality": personality,
        "energy": 0.45 if is_rigid else (0.65 if mode == "pet" else 0.58),
        "elasticity": 0.25 if is_rigid else 0.55,
        "gravity": 0.85,
        "breathing": 0.35 if is_rigid else 0.72,
        "parts": parts,
        "idleGestures": idle_gestures,
        "sequences": sequences,
        "reactions": reactions,
    }
    return part_sprites, motion_profile


def _clip_eyelids_to_silhouette(
    front_sprite: Dict[str, Any],
    eye_open_rows: Sequence[str],
    base_rows: Sequence[str],
    eye_center_in_fb: Tuple[int, int],
) -> None:
    """Clip frontL/frontR eyelid fill pixels that would overhang outside BOTH faceBase & eye socket."""
    fb_h = len(base_rows)
    fb_w = len(base_rows[0]) if fb_h else 0
    ax, ay = front_sprite["anchor"]
    ecx, ecy = eye_center_in_fb
    frames = front_sprite["frames"]
    for fname, rows in list(frames.items()):
        new_rows: List[str] = []
        for r_i, row in enumerate(rows):
            fb_y = ecy + r_i - ay
            chars = list(row)
            for c_i, ch in enumerate(chars):
                if ch == ".":
                    continue
                fb_x = ecx + c_i - ax
                on_body = (0 <= fb_y < fb_h and 0 <= fb_x < fb_w and base_rows[fb_y][fb_x] != ".")
                on_eye = (r_i < len(eye_open_rows) and c_i < len(eye_open_rows[r_i]) and eye_open_rows[r_i][c_i] != ".")
                if not on_body and not on_eye:
                    chars[c_i] = "."
            new_rows.append("".join(chars))
        frames[fname] = new_rows


def build_skin_json(
    norm: Dict[str, Any],
    quant: Dict[str, Any],
    skin_id: str,
    skin_name: str,
    author: str,
    smoke_prop: bool = False,
) -> Dict[str, Any]:
    """Assemble the complete companion-skin/1 JSON dictionary."""
    fb_frames, fb_anchor, eye_log_y, mouth_log_y, cranium_top_log_y, fb_keys = _synthesize_body_poses(
        quant["grid"], norm, quant["body_pal_names"]
    )

    eye_tier = norm.get("eye_tier", "large" if norm.get("use_large_eyes") else "medium")

    # Exact layout offsets relative to faceBase.anchor
    eye_offset_x = norm["eye_dx"] * 2
    eye_offset_y = eye_log_y * 2 - fb_anchor[1]
    mouth_offset_y = mouth_log_y * 2 - fb_anchor[1]

    # Clamp mouth offset so it stays comfortably below eyes
    min_mouth_gap = 12 if eye_tier == "large" else (10 if eye_tier == "medium" else 8)
    mouth_offset_y = max(eye_offset_y + min_mouth_gap, mouth_offset_y)

    eye_sprites, eyes_cfg = build_eyes_and_pupils(eye_tier, quant["iris_col_name"])

    # Clip frontL / frontR eyelids against faceBase silhouette so narrow heads never show overhanging lids
    base_rows = fb_frames["base"]
    eye_l_open = eye_sprites["eyeL"]["frames"]["open"]
    eye_r_open = [r[::-1] for r in eye_l_open]
    _clip_eyelids_to_silhouette(
        eye_sprites["frontL"],
        eye_l_open,
        base_rows,
        (fb_anchor[0] - eye_offset_x, fb_anchor[1] + eye_offset_y),
    )
    _clip_eyelids_to_silhouette(
        eye_sprites["frontR"],
        eye_r_open,
        base_rows,
        (fb_anchor[0] + eye_offset_x, fb_anchor[1] + eye_offset_y),
    )

    cranium_top_virtual_y = cranium_top_log_y * 2
    mouth_sprite = build_mouth_sprite(eye_tier)
    headphones_sprite = build_headphones_sprite(
        base_rows, fb_anchor, eye_offset_y, cranium_top_virtual_y=cranium_top_virtual_y
    )
    part_sprites, motion_profile = build_motion_and_parts(
        norm["mode"],
        base_rows,
        fb_anchor,
        (0, mouth_offset_y),
        quant["hair_col_name"],
        smoke_prop=smoke_prop,
        cranium_top_virtual_y=cranium_top_virtual_y,
        has_ear_gap=bool(norm.get("has_ear_gap", False)),
    )

    # Compute attach anchors clamped strictly to [-90, 90]
    # Note: attach.head sits at cranium_top_y (skull crown between tall ears!) rather than ear tips!
    fh = len(base_rows)
    fw = len(base_rows[0])
    min_y, max_y, min_x, max_x = fh, 0, fw, 0
    for y, row in enumerate(base_rows):
        for x, ch in enumerate(row):
            if ch != ".":
                min_y = min(min_y, y)
                max_y = max(max_y, y)
                min_x = min(min_x, x)
                max_x = max(max_x, x)

    rel_top = min_y - fb_anchor[1]
    rel_crown = max(min_y, cranium_top_virtual_y) - fb_anchor[1]
    rel_bot = max_y - fb_anchor[1]
    rel_right = max_x - fb_anchor[0]

    attach = {
        "head": [0, int(np.clip(rel_crown, -90, 90))],
        "hand": [int(np.clip(rel_right + 4, -90, 90)), int(np.clip(rel_top + int((rel_bot - rel_top) * 0.72), -90, 90))],
        "back": [0, int(np.clip((rel_top + rel_bot) // 2, -90, 90))],
    }

    sprites: Dict[str, Any] = {
        "faceBase": {
            "keys": fb_keys,
            "anchor": [fb_anchor[0], fb_anchor[1]],
            "frames": fb_frames,
        },
        **eye_sprites,
        "mouth": mouth_sprite,
        "headphones": headphones_sprite,
        **part_sprites,
    }

    return {
        "format": "companion-skin/1",
        "id": skin_id,
        "name": skin_name,
        "author": author,
        "accent": quant["accent"],
        "colors": quant["colors"],
        "layout": {
            "eyeOffset": [int(eye_offset_x), int(eye_offset_y)],
            "mouthOffset": [0, int(mouth_offset_y)],
        },
        "attach": attach,
        "faceBase": "faceBase",
        "mouth": "mouth",
        "headphones": "headphones",
        "sprites": sprites,
        "eyes": eyes_cfg,
        "motion": motion_profile,
    }


# ============================================================================
# 7. Stage 5 — Exhaustive Self-Validator & Pico-8 Trading Card Renderer
# ============================================================================


def validate_skin(skin: Dict[str, Any]) -> Tuple[List[str], List[str]]:
    """
    Exhaustively validate `skin` against EVERY rule in src/skins.rs::validate_skin_json,
    src/motion.rs::Profile::check, and Pixel Pal quality contracts (pupil box bounds,
    17 eyes, 15 mouths, 6+ poses, 36 reactions, zero errors & zero warnings).
    """
    errors: List[str] = []
    warnings: List[str] = []

    if not isinstance(skin, dict):
        return ["Root must be a JSON object."], warnings

    name = skin.get("name")
    if not isinstance(name, str) or not name.strip():
        errors.append('Missing or empty string field "name".')
    sid = skin.get("id")
    if not isinstance(sid, str) or not sid.strip():
        errors.append('Missing or empty string field "id".')

    accent = skin.get("accent")
    if accent is not None and (not isinstance(accent, str) or not HEX6_RE.match(accent)):
        errors.append(f'Invalid accent color "{accent}".')

    colors = skin.get("colors")
    if not isinstance(colors, dict) or not colors:
        errors.append('Missing "colors" object.')
        colors = {}
    else:
        for ck, cv in colors.items():
            if not isinstance(cv, str) or not HEX6_RE.match(cv):
                errors.append(f'Color "{ck}" has invalid value "{cv}" (must be #RRGGBB).')
        for req_c in ("body", "hi"):
            if req_c not in colors:
                errors.append(f'Required color "{req_c}" missing from colors.')

    sprites = skin.get("sprites")
    if not isinstance(sprites, dict) or not sprites:
        errors.append('Missing "sprites" object.')
        sprites = {}

    fb_name = skin.get("faceBase", "faceBase")
    if fb_name not in sprites:
        errors.append(f'Missing faceBase sprite "{fb_name}".')

    # Validate every sprite
    for sp_name, sp_obj in sprites.items():
        if not isinstance(sp_obj, dict):
            errors.append(f'Sprite "{sp_name}" must be an object.')
            continue
        if "mirror" in sp_obj and sp_obj["mirror"] is not None:
            m = sp_obj["mirror"]
            if m not in sprites:
                errors.append(f'Sprite "{sp_name}" mirrors missing sprite "{m}".')
            continue
        frames = sp_obj.get("frames")
        if not isinstance(frames, dict) or not frames:
            errors.append(f'Sprite "{sp_name}" has no frames.')
            continue
        keys = sp_obj.get("keys") or {}
        for ch, cname in keys.items():
            if cname not in colors:
                errors.append(f'Sprite "{sp_name}" key "{ch}" references unknown color "{cname}".')
        exp_w: Optional[int] = None
        exp_h: Optional[int] = None
        for fname, rows in frames.items():
            if not isinstance(rows, list) or not rows:
                errors.append(f'Sprite "{sp_name}" frame "{fname}" must be non-empty list of strings.')
                continue
            if exp_h is None:
                exp_h = len(rows)
            elif len(rows) != exp_h:
                warnings.append(f'Sprite "{sp_name}" frame "{fname}" height {len(rows)} != {exp_h}.')
            for r_i, row in enumerate(rows):
                if not isinstance(row, str):
                    errors.append(f'Sprite "{sp_name}" frame "{fname}" row {r_i} not str.')
                    continue
                if exp_w is None:
                    exp_w = len(row)
                elif len(row) != exp_w:
                    errors.append(f'Sprite "{sp_name}" frame "{fname}" row {r_i} width {len(row)} != {exp_w}.')
                    break
                for ch in row:
                    if ch not in (".", " ") and ch not in keys:
                        errors.append(f'Sprite "{sp_name}" frame "{fname}" uses undeclared char "{ch}".')
                        break

    # faceBase specific checks
    if fb_name in sprites and isinstance(sprites[fb_name].get("frames"), dict):
        fb_frames = sprites[fb_name]["frames"]
        for pose in REQUIRED_BODY_POSES:
            if pose not in fb_frames:
                errors.append(f'faceBase missing required pose "{pose}".')
        base_rows = fb_frames.get("base", [])
        if base_rows:
            bh, bw = len(base_rows), len(base_rows[0])
            if bw > 118 or bh > 96:
                errors.append(f"faceBase dimensions {bw}x{bh} exceed limit 118x96.")

    # Eyes, frontL, frontR, pupil box checks
    eyes_cfg = skin.get("eyes")
    if not isinstance(eyes_cfg, dict) or not isinstance(eyes_cfg.get("frames"), dict):
        errors.append('Missing "eyes.frames" configuration.')
    else:
        eframes = eyes_cfg["frames"]
        eye_l = sprites.get("eyeL", {})
        front_l = sprites.get("frontL", {})
        front_r = sprites.get("frontR", {})
        pupil_sp = sprites.get("pupil", {})

        for req_e in EYE_FRAMES_17:
            if req_e not in eframes:
                errors.append(f'eyes.frames missing "{req_e}".')
            if req_e not in (eye_l.get("frames") or {}):
                errors.append(f'eyeL missing frame "{req_e}".')
            if req_e not in (front_l.get("frames") or {}):
                errors.append(f'frontL missing frame "{req_e}".')
            if req_e not in (front_r.get("frames") or {}):
                errors.append(f'frontR missing frame "{req_e}".')

        # Verify frontR mirror anchor & asymmetric think
        fl_frames = front_l.get("frames") or {}
        fr_frames = front_r.get("frames") or {}
        if fl_frames and fr_frames:
            w_el = len(next(iter(fl_frames.values()))[0])
            fl_ax = (front_l.get("anchor") or [0, 0])[0]
            fr_ax = (front_r.get("anchor") or [0, 0])[0]
            if fr_ax != w_el - 1 - fl_ax:
                errors.append(f"frontR anchor[0]={fr_ax} must equal w-1-frontL.anchor[0]={w_el - 1 - fl_ax}.")
            if any(ch != "." for row in fr_frames.get("think", []) for ch in row):
                errors.append('frontR frame "think" must be transparent for asymmetric eyebrow.')

        # Verify pupil sizes & strict sclera containment for every open-eye frame!
        p_frames = pupil_sp.get("frames") or {}
        for ps in ("S", "M", "L"):
            if ps not in p_frames:
                errors.append(f'pupil missing size "{ps}".')
        if "L" in p_frames and isinstance(eye_l.get("frames"), dict):
            pax, pay = pupil_sp.get("anchor", [0, 0])
            l_rows = p_frames["L"]
            l_pts = [
                (px - pax, py - pay)
                for py, row in enumerate(l_rows)
                for px, ch in enumerate(row)
                if ch != "."
            ]
            for ef_name, spec in eframes.items():
                if spec.get("pupil") == "auto":
                    box = spec.get("box")
                    if not isinstance(box, list) or len(box) != 4:
                        errors.append(f'eyes.frames.{ef_name} missing valid 4-element box.')
                        continue
                    x0, y0, x1, y1 = box
                    erows = eye_l["frames"].get(ef_name, [])
                    eh = len(erows)
                    ew = len(erows[0]) if eh else 0
                    overflow = False
                    for lx in range(x0, x1 + 1):
                        for ly in range(y0, y1 + 1):
                            for dx, dy in l_pts:
                                ex, ey = lx + dx, ly + dy
                                if not (0 <= ex < ew and 0 <= ey < eh) or erows[ey][ex] != "w":
                                    overflow = True
                                    break
                            if overflow:
                                break
                        if overflow:
                            break
                    if overflow:
                        errors.append(f'Pupil "L" overflows sclera in eyes.frames.{ef_name} with box={box}.')

    # Mouth checks
    mouth_sp = sprites.get(skin.get("mouth", "mouth"), {})
    m_frames = mouth_sp.get("frames") or {}
    for mf in MOUTH_FRAMES_15:
        if mf not in m_frames:
            errors.append(f'mouth missing frame "{mf}".')
    if len(m_frames) >= len(MOUTH_FRAMES_15):
        seen_m: Dict[Tuple[str, ...], str] = {}
        for mf in MOUTH_FRAMES_15:
            sig = tuple(m_frames[mf])
            if sig in seen_m:
                warnings.append(f'mouth frame "{mf}" is identical to "{seen_m[sig]}".')
            seen_m[sig] = mf

    # Headphones check
    hp_name = skin.get("headphones")
    if hp_name:
        hp_frames = (sprites.get(hp_name) or {}).get("frames") or {}
        if "on" not in hp_frames:
            errors.append(f'headphones "{hp_name}" missing "on" frame.')

    # Attach check
    attach = skin.get("attach")
    if attach is not None:
        if not isinstance(attach, dict):
            errors.append('"attach" must be an object.')
        else:
            for ak, av in attach.items():
                if ak not in ("head", "neck", "hand", "back"):
                    warnings.append(f'Unknown attach key "{ak}".')
                elif not (isinstance(av, list) and len(av) == 2 and all(isinstance(v, int) and -90 <= v <= 90 for v in av)):
                    errors.append(f'attach.{ak} must be [x, y] integers in [-90, 90].')

    # Motion Profile check (mirrors src/motion.rs::Profile::check)
    motion = skin.get("motion")
    if not isinstance(motion, dict):
        errors.append('Missing "motion" profile.')
    else:
        if motion.get("style") not in STYLES:
            warnings.append(f'motion.style={motion.get("style")}')
        if motion.get("personality") not in TRAITS:
            warnings.append(f'motion.personality={motion.get("personality")}')
        for fkey in ("energy", "elasticity", "gravity", "breathing"):
            val = motion.get(fkey)
            if not isinstance(val, (int, float)) or not (0.0 <= float(val) <= 1.0):
                warnings.append(f"motion.{fkey} out of 0..1 ({val})")
        parts = motion.get("parts", [])
        if len(parts) > 16:
            warnings.append("motion.parts > 16")
        for p in parts:
            ok = (
                p.get("sprite") in sprites
                and p.get("layer") in ("behind", "front")
                and p.get("motion") in ("wave", "rotate", "lift", "slide", "pulse")
                and isinstance(p.get("periodMs"), int)
                and 100 <= p["periodMs"] <= 60000
                and isinstance(p.get("amplitude"), (int, float))
                and 0.0 <= float(p["amplitude"]) <= 32.0
                and all(isinstance(v, int) and -180 <= v <= 180 for v in (p.get("offset", []) + p.get("pivot", [])))
                and abs(float(p.get("phase", 0.0))) <= 360.0
            )
            if not ok:
                warnings.append(f'motion.parts.{p.get("sprite")} invalid')

        fb_frame_names = set((sprites.get(fb_name) or {}).get("frames", {}).keys())
        seqs = motion.get("sequences", {})
        for sk, sv in seqs.items():
            ok = (
                sk not in MOVES
                and isinstance(sv.get("frames"), list)
                and 1 <= len(sv["frames"]) <= 64
                and isinstance(sv.get("frameMs"), int)
                and 30 <= sv["frameMs"] <= 2000
                and isinstance(sv.get("repeats"), int)
                and 1 <= sv["repeats"] <= 16
                and isinstance(sv.get("transitionMs"), int)
                and 100 <= sv["transitionMs"] <= 300
                and all(f in fb_frame_names for f in sv["frames"])
            )
            if not ok:
                warnings.append(f"motion.sequences.{sk} invalid")

        valid_moves = set(MOVES) | set(seqs.keys())
        gestures = motion.get("idleGestures", [])
        if len(gestures) < 6:
            warnings.append(f"motion.idleGestures has {len(gestures)} (< 6)")
        for g in gestures:
            if g not in valid_moves:
                warnings.append(f"motion.idleGestures unknown move {g}")

        reactions = motion.get("reactions", {})
        for rk, rv in reactions.items():
            if rk not in EVENTS_ALL:
                warnings.append(f"motion.reactions.{rk} unknown event")
            for mv in rv:
                if mv not in valid_moves:
                    warnings.append(f"motion.reactions.{rk} unknown move {mv}")
        for ev in REACTION_EVENTS:
            lst = reactions.get(ev, [])
            if not lst:
                errors.append(f'motion.reactions missing event "{ev}".')
            if ev in ("joy", "surprise") and len(lst) < 3:
                warnings.append(f'motion.reactions.{ev} should have >= 3 choices.')
            if ev in ("sleep", "wake") and len(lst) < 2:
                warnings.append(f'motion.reactions.{ev} should have >= 2 choices.')

    return errors, warnings


def _resolve_sprite_frame(
    skin: Dict[str, Any],
    sp_name: str,
    frame_name: str,
) -> Optional[Tuple[List[str], Dict[str, str], Tuple[int, int]]]:
    sprites = skin.get("sprites", {})
    sp = sprites.get(sp_name)
    if not sp:
        return None
    if "mirror" in sp and sp["mirror"]:
        base = _resolve_sprite_frame(skin, sp["mirror"], frame_name)
        if base is None:
            return None
        rows, keys, (ax, ay) = base
        w = len(rows[0]) if rows else 0
        return [r[::-1] for r in rows], keys, (w - 1 - ax, ay)
    frames = sp.get("frames", {})
    rows = frames.get(frame_name) or next(iter(frames.values()), None)
    if not rows:
        return None
    keys = sp.get("keys", {})
    h, w = len(rows), len(rows[0])
    anchor = sp.get("anchor") or [w // 2, h // 2]
    return rows, keys, (int(anchor[0]), int(anchor[1]))


def render_preview_stage(
    skin: Dict[str, Any],
    body_frame: str = "happy",
    eye_frame: str = "open",
    mouth_frame: str = "happy",
    pupil_size: str = "M",
) -> Image.Image:
    """
    Software-composite the skin onto Pixel Pal's 180x158 virtual stage, matching
    src/skin_engine.rs (parts behind -> faceBase -> parts front -> eyes -> pupils -> frontL/R -> mouth).
    """
    stage = np.zeros((STAGE_H, STAGE_W, 4), dtype=np.uint8)
    palette = {k: hex_to_rgb(v) for k, v in skin.get("colors", {}).items()}

    def blit(sp_name: str, fname: str, px: int, py: int, override_pivot: Optional[Tuple[int, int]] = None) -> None:
        resolved = _resolve_sprite_frame(skin, sp_name, fname)
        if resolved is None:
            return
        rows, keys, (ax, ay) = resolved
        if override_pivot is not None:
            ax, ay = override_pivot
        for r_i, row in enumerate(rows):
            dy = py + r_i - ay
            if dy < 0 or dy >= STAGE_H:
                continue
            for c_i, ch in enumerate(row):
                if ch in (".", " "):
                    continue
                dx = px + c_i - ax
                if 0 <= dx < STAGE_W:
                    cname = keys.get(ch)
                    if cname and cname in palette:
                        r, g, b = palette[cname]
                        stage[dy, dx] = (r, g, b, 255)

    cx, cy = STAGE_CX, STAGE_CY
    parts = (skin.get("motion") or {}).get("parts", [])

    # 1. Parts behind
    for p in parts:
        if p.get("layer") == "behind":
            ox, oy = p.get("offset", [0, 0])
            pv = p.get("pivot", [0, 0])
            blit(p["sprite"], "base", cx + ox, cy + oy, override_pivot=(pv[0], pv[1]))

    # 2. faceBase
    blit(skin.get("faceBase", "faceBase"), body_frame, cx, cy)

    # 3. Parts front
    for p in parts:
        if p.get("layer") == "front":
            ox, oy = p.get("offset", [0, 0])
            pv = p.get("pivot", [0, 0])
            blit(p["sprite"], "base", cx + ox, cy + oy, override_pivot=(pv[0], pv[1]))

    # 4. Eyes + Pupils + Front eyelids
    layout = skin.get("layout", {})
    eox, eoy = layout.get("eyeOffset", [33, -7])
    mox, moy = layout.get("mouthOffset", [0, 21])
    eye_lx, eye_rx, eye_y = cx - eox, cx + eox, cy + eoy

    blit("eyeL", eye_frame, eye_lx, eye_y)
    blit("eyeR", eye_frame, eye_rx, eye_y)

    ef_spec = ((skin.get("eyes") or {}).get("frames") or {}).get(eye_frame, {})
    if ef_spec.get("pupil") == "auto":
        box = ef_spec.get("box")
        el_res = _resolve_sprite_frame(skin, "eyeL", eye_frame)
        er_res = _resolve_sprite_frame(skin, "eyeR", eye_frame)
        if box and el_res and er_res:
            x0, y0, x1, y1 = box
            el_w = len(el_res[0][0])
            # Left pupil
            lx = (x0 + x1) // 2
            ly = (y0 + y1) // 2
            blit("pupil", pupil_size, eye_lx - el_res[2][0] + lx, eye_y - el_res[2][1] + ly)
            # Right pupil (mirrored box)
            rx0, rx1 = el_w - 1 - x1, el_w - 1 - x0
            rx = (rx0 + rx1) // 2
            blit("pupil", pupil_size, eye_rx - er_res[2][0] + rx, eye_y - er_res[2][1] + ly)

    blit("frontL", eye_frame, eye_lx, eye_y)
    blit("frontR", eye_frame, eye_rx, eye_y)

    # 5. Mouth
    blit(skin.get("mouth", "mouth"), mouth_frame, cx + mox, cy + moy)

    return Image.fromarray(stage, mode="RGBA")


def _draw_pixel_text(
    img: Image.Image,
    text: str,
    x: int,
    y: int,
    color: Tuple[int, int, int, int],
    scale: int = 1,
    center_w: Optional[int] = None,
    shadow: Optional[Tuple[int, int, int, int]] = None,
) -> None:
    """Render crisp retro 5x7 bitmap text (falls back gracefully for non-ASCII)."""
    up = text.upper()
    ascii_supported = all(ch in PIXEL_FONT_5X7 for ch in up)
    if not ascii_supported:
        draw = ImageDraw.Draw(img)
        font = ImageFont.load_default()
        bbox = draw.textbbox((0, 0), text, font=font)
        tw = bbox[2] - bbox[0]
        tx = x + (center_w - tw) // 2 if center_w is not None else x
        if shadow:
            draw.text((tx + 1, y + 1), text, fill=shadow, font=font)
        draw.text((tx, y), text, fill=color, font=font)
        return

    char_w = 6 * scale
    total_w = max(0, len(up) * char_w - scale)
    tx = x + (center_w - total_w) // 2 if center_w is not None else x
    draw = ImageDraw.Draw(img)
    for idx, ch in enumerate(up):
        glyph = PIXEL_FONT_5X7[ch]
        gx = tx + idx * char_w
        for r_i, row in enumerate(glyph):
            for c_i, bit in enumerate(row):
                if bit == "1":
                    px = gx + c_i * scale
                    py = y + r_i * scale
                    if shadow:
                        draw.rectangle([px + scale, py + scale, px + 2 * scale - 1, py + 2 * scale - 1], fill=shadow)
                    draw.rectangle([px, py, px + scale - 1, py + scale - 1], fill=color)


def render_trading_card(
    skin: Dict[str, Any],
    json_str: str,
    card_path: Path,
    mode_label: str = "chibi",
) -> None:
    """
    Render a Pico-8 style 360x460 Pixel Pal Skin Trading Card PNG with the full
    skin JSON embedded inside a PNG `tEXt` chunk under keyword "pixelpal-skin".
    """
    CW, CH = 360, 460
    accent = hex_to_rgb(skin.get("accent", "#7dd3fc"))
    hi_col = hex_to_rgb(skin["colors"].get("hi", "#e0f2fe"))
    body_col = hex_to_rgb(skin["colors"].get("body", "#64748b"))

    bg_dark = (18, 19, 31, 255)
    panel_dark = (26, 28, 46, 255)
    stage_bg_a = (31, 35, 58, 255)
    stage_bg_b = (36, 40, 66, 255)
    border_outer = (10, 11, 18, 255)
    accent_rgba = (*accent, 255)
    hi_rgba = (*hi_col, 255)
    dim_text = (158, 168, 196, 255)
    white_rgba = (244, 247, 255, 255)
    shadow_rgba = (8, 9, 16, 255)

    card = Image.new("RGBA", (CW, CH), bg_dark)
    draw = ImageDraw.Draw(card)

    # Outer pixel card frame (beveled retro cartridge look)
    draw.rectangle([4, 4, CW - 5, CH - 5], outline=border_outer, width=2)
    draw.rectangle([8, 8, CW - 9, CH - 9], outline=accent_rgba, width=2)
    draw.rectangle([12, 12, CW - 13, CH - 13], outline=(46, 52, 82, 255), width=2)

    # Corner pixel rivets
    for rx, ry in ((16, 16), (CW - 22, 16), (16, CH - 22), (CW - 22, CH - 22)):
        draw.rectangle([rx, ry, rx + 5, ry + 5], fill=accent_rgba)
        draw.rectangle([rx, ry, rx + 2, ry + 2], fill=hi_rgba)

    # Header bar
    draw.rectangle([20, 22, CW - 21, 46], fill=panel_dark, outline=(52, 58, 92, 255), width=2)
    _draw_pixel_text(card, "PIXEL PAL", 28, 29, hi_rgba, scale=1, shadow=shadow_rgba)
    badge_txt = mode_label.upper()[:8]
    bw = len(badge_txt) * 6 + 10
    draw.rectangle([CW - 26 - bw, 26, CW - 26, 42], fill=(*body_col, 255), outline=accent_rgba, width=1)
    _draw_pixel_text(card, badge_txt, CW - 26 - bw, 31, white_rgba, scale=1, center_w=bw)

    # Character Showcase Viewport (checkerboard retro pixel stage)
    vx0, vy0, vx1, vy1 = 20, 54, CW - 21, 304
    draw.rectangle([vx0 - 2, vy0 - 2, vx1 + 2, vy1 + 2], fill=border_outer)
    draw.rectangle([vx0, vy0, vx1, vy1], fill=stage_bg_a, outline=accent_rgba, width=2)

    # Subtle 8x8 pixel checkerboard inside viewport
    tile = 10
    for ty in range(vy0 + 2, vy1 - 2, tile):
        for tx in range(vx0 + 2, vx1 - 2, tile):
            if ((tx // tile) + (ty // tile)) % 2 == 0:
                draw.rectangle([tx, ty, min(tx + tile - 1, vx1 - 2), min(ty + tile - 1, vy1 - 2)], fill=stage_bg_b)

    # Render full composited character (happy pose + open eyes + M pupil + happy mouth!)
    stage_img = render_preview_stage(skin, body_frame="happy", eye_frame="open", mouth_frame="happy", pupil_size="M")
    bbox = stage_img.getbbox()
    if bbox:
        cropped = stage_img.crop(bbox)
    else:
        cropped = stage_img

    # Scale 3x nearest-neighbor (fitting inside viewport; 2x fallback only if > viewport)
    vw, vh = (vx1 - vx0 - 16), (vy1 - vy0 - 24)
    scale = 3
    if cropped.width * 3 > vw or cropped.height * 3 > vh:
        scale = max(1, min(vw // max(cropped.width, 1), vh // max(cropped.height, 1)))
    scaled = cropped.resize((cropped.width * scale, cropped.height * scale), Image.Resampling.NEAREST)

    # Floor pixel shadow underneath character feet
    px_x = vx0 + (vx1 - vx0 - scaled.width) // 2
    px_y = vy1 - 16 - scaled.height
    if px_y < vy0 + 8:
        px_y = vy0 + (vy1 - vy0 - scaled.height) // 2
    sh_rx = max(24, int(scaled.width * 0.34))
    sh_y = min(vy1 - 12, px_y + scaled.height - 2)
    draw.ellipse([CW // 2 - sh_rx, sh_y - 5, CW // 2 + sh_rx, sh_y + 5], fill=(10, 12, 22, 180))

    card.alpha_composite(scaled, (px_x, px_y))

    # Character Name Plate
    name_txt = skin.get("name", "PIXEL PAL")[:18]
    _draw_pixel_text(card, name_txt, 20, 316, white_rgba, scale=2, center_w=CW - 40, shadow=shadow_rgba)
    author_txt = f"ID: {skin.get('id', 'skin')[:16]}  BY {skin.get('author', 'PHOTO')[:16]}"
    _draw_pixel_text(card, author_txt, 20, 338, dim_text, scale=1, center_w=CW - 40)

    # Palette Swatches Strip
    pal_vals = list(skin.get("colors", {}).values())[:14]
    n_sw = max(1, len(pal_vals))
    sw_gap = 4
    sw_w = min(20, (CW - 48 - sw_gap * (n_sw - 1)) // n_sw)
    total_sw_w = n_sw * sw_w + (n_sw - 1) * sw_gap
    sx0 = (CW - total_sw_w) // 2
    sy0 = 356
    for i, hx in enumerate(pal_vals):
        sx = sx0 + i * (sw_w + sw_gap)
        rgb = hex_to_rgb(hx)
        draw.rectangle([sx - 1, sy0 - 1, sx + sw_w, sy0 + 18], fill=border_outer)
        draw.rectangle([sx, sy0, sx + sw_w - 1, sy0 + 17], fill=(*rgb, 255))
        # Tiny top specular pixel
        draw.rectangle([sx + 1, sy0 + 1, sx + sw_w - 2, sy0 + 2], fill=(255, 255, 255, 70))

    # Motion & Trait Stat Pills
    motion = skin.get("motion", {})
    stats = [
        f"STYLE:{str(motion.get('style', 'organic'))[:9]}",
        f"TRAIT:{str(motion.get('personality', 'playful'))[:9]}",
        f"PARTS:{len(motion.get('parts', []))}",
    ]
    pill_y = 386
    pill_w = 102
    pill_gap = 7
    px_start = (CW - (pill_w * 3 + pill_gap * 2)) // 2
    for i, st in enumerate(stats):
        bx = px_start + i * (pill_w + pill_gap)
        draw.rectangle([bx, pill_y, bx + pill_w, pill_y + 22], fill=panel_dark, outline=(56, 64, 102, 255), width=2)
        _draw_pixel_text(card, st, bx, pill_y + 8, hi_rgba, scale=1, center_w=pill_w)

    # Footer Banner
    draw.rectangle([20, 418, CW - 21, 440], fill=panel_dark, outline=accent_rgba, width=2)
    _draw_pixel_text(
        card,
        "PIXEL PAL SKIN CARD — DRAG ONTO PET",
        20,
        426,
        white_rgba,
        scale=1,
        center_w=CW - 40,
        shadow=shadow_rgba,
    )

    # Embed complete skin JSON inside PNG tEXt chunk ("pixelpal-skin")
    # Ensure pure ASCII JSON (\uXXXX for non-ASCII) so PNG always emits a standard tEXt chunk!
    ascii_json = json.dumps(skin, ensure_ascii=True, separators=(",", ":"))
    png_info = PngImagePlugin.PngInfo()
    png_info.add_text("pixelpal-skin", ascii_json)

    card_path.parent.mkdir(parents=True, exist_ok=True)
    card.save(card_path, format="PNG", pnginfo=png_info)


# ============================================================================
# 8. High-Level Pipeline & CLI
# ============================================================================


def slugify(text: str) -> str:
    slug = re.sub(r"[^a-z0-9]+", "-", text.lower()).strip("-")
    return slug or "photo-pal"


def get_install_skins_dir() -> Path:
    if sys.platform == "win32":
        appdata = os.environ.get("APPDATA")
        base = Path(appdata) if appdata else Path.home() / "AppData" / "Roaming"
        return base / "com.vaban.pixel-pal" / "skins"
    if sys.platform == "darwin":
        return Path.home() / "Library" / "Application Support" / "com.vaban.pixel-pal" / "skins"
    return Path.home() / ".config" / "com.vaban.pixel-pal" / "skins"


def parse_bbox(raw: Optional[str]) -> Optional[Tuple[int, int, int, int]]:
    if not raw:
        return None
    parts = [int(p.strip()) for p in raw.split(",")]
    if len(parts) != 4 or parts[2] <= 0 or parts[3] <= 0:
        raise ValueError("--bbox must be x,y,w,h with positive width and height")
    return (parts[0], parts[1], parts[2], parts[3])


def generate_skin_from_photo(
    input_path: Path,
    output_json: Optional[Path] = None,
    card_path: Optional[Path] = None,
    skin_id: Optional[str] = None,
    skin_name: Optional[str] = None,
    author: str = "Photo to Skin",
    mode: str = "auto",
    bg_tol: float = 1.0,
    bbox: Optional[Tuple[int, int, int, int]] = None,
    smoke_prop: bool = False,
    rembg_mode: str = "auto",
    install: bool = False,
) -> Dict[str, Any]:
    """Full end-to-end photo -> Pixel Pal skin JSON + Trading Card PNG pipeline."""
    stem = input_path.stem
    final_name = skin_name.strip() if skin_name and skin_name.strip() else stem.replace("_", " ").replace("-", " ").title()
    final_id = slugify(skin_id) if skin_id else slugify(final_name)

    if output_json is None:
        output_json = Path(f"{final_id}.json")
    if card_path is None:
        if output_json.suffix.lower() == ".json":
            card_path = output_json.with_suffix(".card.png")
        else:
            card_path = Path(f"{final_id}.card.png")

    # Stage 1: Load & segment foreground
    img = load_image_rgba(input_path, bbox=bbox)
    rgba_work, fg_mask = segment_foreground(img, bg_tol=bg_tol, use_rembg=rembg_mode)
    rgba_crop, fg_crop = crop_to_mask(rgba_work, fg_mask)

    # Stage 2: Classify framing & chibi normalize
    sil_info = analyze_silhouette(rgba_crop[..., :3], fg_crop)
    detected_mode = classify_framing(sil_info, requested_mode=mode)
    norm = normalize_character_grid(rgba_crop, fg_crop, detected_mode, sil_info)

    # Stage 3: Perceptual OKLab quantization & 3-tone cel shading
    quant = quantize_and_shade(norm, smoke_prop=smoke_prop)

    # Stage 4: Face rig cutout & complete Pixel Pal animation synthesis
    skin = build_skin_json(
        norm=norm,
        quant=quant,
        skin_id=final_id,
        skin_name=final_name,
        author=author,
        smoke_prop=smoke_prop,
    )

    # Stage 5: Exhaustive self-validation
    errors, warnings = validate_skin(skin)
    if errors or warnings:
        raise RuntimeError(f"Generated skin failed self-validation! errors={errors} warnings={warnings}")

    json_str = json.dumps(skin, indent=2, ensure_ascii=False)
    output_json.parent.mkdir(parents=True, exist_ok=True)
    output_json.write_text(json_str, encoding="utf-8")

    # Render Pico-8 style Skin Trading Card PNG with embedded "pixelpal-skin" tEXt chunk
    mode_badge = "CHIBI" if detected_mode in ("full", "half") else detected_mode.upper()
    render_trading_card(skin, json_str, card_path, mode_label=mode_badge)

    installed_path: Optional[Path] = None
    if install:
        skins_dir = get_install_skins_dir()
        skins_dir.mkdir(parents=True, exist_ok=True)
        installed_path = skins_dir / f"{final_id}.json"
        shutil.copy2(output_json, installed_path)

    return {
        "skin": skin,
        "mode": detected_mode,
        "output_json": output_json,
        "card_path": card_path,
        "installed_path": installed_path,
        "errors": errors,
        "warnings": warnings,
    }


def build_arg_parser() -> argparse.ArgumentParser:
    p = argparse.ArgumentParser(
        description="Convert any photo into a valid animated Pixel Pal skin JSON + Pico-8 Trading Card PNG."
    )
    p.add_argument("input_image", type=Path, help="Input photo path (PNG, JPG, WEBP, etc.)")
    p.add_argument("-o", "--output", type=Path, default=None, help="Output skin JSON path (default: <id>.json)")
    p.add_argument("--id", dest="skin_id", default=None, help="Skin ID slug")
    p.add_argument("--name", dest="skin_name", default=None, help="Character display name")
    p.add_argument("--author", default="Photo to Skin", help="Author name")
    p.add_argument(
        "--mode",
        choices=("auto", "full", "half", "portrait", "pet", "object"),
        default="auto",
        help="Framing mode override (default: auto)",
    )
    p.add_argument("--bg-tol", type=float, default=1.0, help="Background color tolerance multiplier (default: 1.0)")
    p.add_argument("--bbox", default=None, help="Optional crop bounding box x,y,w,h")
    p.add_argument("--smoke-prop", action="store_true", help="Add animated cigarette, pulsing ember, and rising smoke wisps")
    p.add_argument("--rembg", choices=("auto", "off"), default="auto", help="Use rembg if installed (default: auto)")
    p.add_argument("--card", type=Path, default=None, help="Output Trading Card PNG path (default: <id>.card.png)")
    p.add_argument("--install", action="store_true", help="Also copy generated JSON into Pixel Pal skins directory")
    return p


def main(argv: Optional[Sequence[str]] = None) -> int:
    parser = build_arg_parser()
    args = parser.parse_args(argv)
    if not args.input_image.exists():
        print(f"Error: input image not found: {args.input_image}", file=sys.stderr)
        return 1

    bbox = parse_bbox(args.bbox)
    result = generate_skin_from_photo(
        input_path=args.input_image,
        output_json=args.output,
        card_path=args.card,
        skin_id=args.skin_id,
        skin_name=args.skin_name,
        author=args.author,
        mode=args.mode,
        bg_tol=args.bg_tol,
        bbox=bbox,
        smoke_prop=args.smoke_prop,
        rembg_mode=args.rembg,
        install=args.install,
    )

    skin = result["skin"]
    fb_base = skin["sprites"]["faceBase"]["frames"]["base"]
    print(f"Generated Pixel Pal skin '{skin['name']}' (id={skin['id']}, mode={result['mode']})")
    print(f"  faceBase: {len(fb_base[0])}x{len(fb_base)}, palette: {len(skin['colors'])} colors, parts: {len(skin['motion']['parts'])}")
    print(f"  JSON:     {result['output_json']}")
    print(f"  Card PNG: {result['card_path']}")
    if result["installed_path"]:
        print(f"  Installed:{result['installed_path']}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
