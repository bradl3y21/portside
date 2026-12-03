#!/usr/bin/env python3
"""Texture MCP: CC0 downloads and PBR map processing for local agents.

CPU-only. Sources and outputs stay inside the project folder. The tools cover
the gaps the asset servers leave: decal cropping with alpha, ORM packing, map
inspection and resizing.
"""
import io
import json
import os
import re
import sys
import tempfile
import urllib.request
import zipfile
from pathlib import Path

from PIL import Image, ImageOps, ImageStat

if hasattr(sys.stdout, "reconfigure"):
    sys.stdin.reconfigure(encoding="utf-8", errors="replace")
    sys.stdout.reconfigure(encoding="utf-8", errors="replace")
    sys.stderr.reconfigure(encoding="utf-8", errors="replace")

SERVER = {"name": "texture", "version": "0.1.0"}
PROTOCOL = "2024-11-05"
CAP = 12_000
UA = {"User-Agent": "portside-texture-mcp/0.1"}


def text_result(text: str, error: bool = False) -> dict:
    if len(text) > CAP:
        text = text[:CAP] + f"\n... truncated ({len(text)} chars)"
    return {"content": [{"type": "text", "text": text}], "isError": error}


def project_dir(args: dict) -> Path:
    raw = (args.get("project") or os.environ.get("PORTSIDE_PROJECT") or "").strip()
    if not raw:
        raise ValueError("project is required (the project folder)")
    path = Path(raw).expanduser().resolve()
    if not path.is_dir():
        raise ValueError(f"not a folder: {path}")
    return path


def inside(root: Path, rel: str) -> Path:
    rel = (rel or "").strip()
    if not rel:
        raise ValueError("path is required")
    path = (root / rel).resolve()
    try:
        path.relative_to(root)
    except ValueError:
        raise ValueError(f"{rel} escapes the project")
    return path


def fetch(url: str, dest: Path) -> None:
    req = urllib.request.Request(url, headers=UA)
    with urllib.request.urlopen(req, timeout=120) as response:
        dest.write_bytes(response.read())


def download_zip(url: str) -> list[Path]:
    with tempfile.TemporaryDirectory() as tmp:
        zpath = Path(tmp) / "asset.zip"
        fetch(url, zpath)
        out: list[Path] = []
        with zipfile.ZipFile(zpath) as archive:
            for name in archive.namelist():
                if name.endswith("/") or name.startswith("__MACOSX"):
                    continue
                clean = Path(name).name
                if not clean:
                    continue
                target = Path(tmp) / "extract" / clean
                target.parent.mkdir(parents=True, exist_ok=True)
                with archive.open(name) as src, open(target, "wb") as dst:
                    dst.write(src.read())
                out.append(target)
        return out


def tools() -> list[dict]:
    return [
        {
            "name": "image_info",
            "description": "Size, mode and luminance stats of an image inside the project. CPU-only.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "project": {"type": "string"},
                    "path": {"type": "string", "description": "Project-relative image"}
                },
                "required": ["project", "path"],
            },
        },
        {
            "name": "ambientcg_download",
            "description": "Download and extract an ambientCG CC0 material set into the project. Returns the file list and source URL.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "project": {"type": "string"},
                    "asset": {"type": "string", "description": "e.g. Asphalt033, Concrete049, AsphaltDamageSet001"},
                    "resolution": {"type": "string", "description": "1K-JPG, 2K-JPG, 1K-PNG, ..."},
                    "out_dir": {"type": "string", "description": "Project-relative folder, default compositions/media"}
                },
                "required": ["project", "asset"],
            },
        },
        {
            "name": "polyhaven_hdri",
            "description": "Download a Poly Haven CC0 HDRI into the project. Asset id is the Poly Haven slug, e.g. kloofendal_overcast_puresky.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "project": {"type": "string"},
                    "asset": {"type": "string"},
                    "resolution": {"type": "string", "description": "1k, 2k or 4k"},
                    "out_dir": {"type": "string", "description": "Project-relative folder, default compositions/media"}
                },
                "required": ["project", "asset"],
            },
        },
        {
            "name": "crop_decal",
            "description": "Crop a colour decal by its opacity mask into an RGBA PNG, and crop the matching normal map. Use it on an ambientCG damage atlas.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "project": {"type": "string"},
                    "color": {"type": "string", "description": "Project-relative colour map"},
                    "opacity": {"type": "string", "description": "Project-relative opacity/greyscale mask"},
                    "normal": {"type": "string", "description": "Optional project-relative NormalGL map"},
                    "out": {"type": "string", "description": "Project-relative RGBA .png"},
                    "normal_out": {"type": "string", "description": "Project-relative normal .png"},
                    "box": {"type": "string", "description": "Optional x0,y0,x1,y1 crop; default alpha bounds"},
                    "margin": {"type": "integer", "description": "Pixels around the alpha bounds, default 6"}
                },
                "required": ["project", "color", "opacity", "out"],
            },
        },
        {
            "name": "pack_orm",
            "description": "Pack ambient occlusion (R), roughness (G) and metalness (B) into one glTF-style map. Omit metalness for a black/zero blue channel.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "project": {"type": "string"},
                    "ao": {"type": "string", "description": "Project-relative occlusion map (greyscale)"},
                    "roughness": {"type": "string", "description": "Project-relative roughness map (greyscale)"},
                    "metalness": {"type": "string", "description": "Optional project-relative metalness map"},
                    "out": {"type": "string", "description": "Project-relative output .png"}
                },
                "required": ["project", "ao", "roughness", "out"],
            },
        },
        {
            "name": "resize_image",
            "description": "Resize an image inside the project, optionally changing its format. CPU-only.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "project": {"type": "string"},
                    "src": {"type": "string"},
                    "out": {"type": "string"},
                    "width": {"type": "integer"},
                    "height": {"type": "integer"}
                },
                "required": ["project", "src", "out", "width", "height"],
            },
        },
    ]


def load(path: Path, mode: str) -> Image.Image:
    return Image.open(path).convert(mode)


def call(name: str, args: dict) -> dict:
    tmp_files: list[Path] = []
    try:
        root = project_dir(args)
        if name == "image_info":
            path = inside(root, str(args.get("path") or ""))
            img = Image.open(path)
            grey = ImageOps.grayscale(img)
            stat = ImageStat.Stat(grey)
            return text_result(
                f"{path.relative_to(root).as_posix()}: {img.width}x{img.height} {img.mode}\n"
                f"mean luma {stat.mean[0] / 255:.3f}, extrema {stat.extrema[0]}"
            )
        if name == "ambientcg_download":
            asset = str(args.get("asset") or "").strip()
            resolution = str(args.get("resolution") or "1K-JPG").strip()
            if not re.fullmatch(r"[A-Za-z0-9]+", asset):
                raise ValueError("asset must be a plain ambientCG id")
            if not re.fullmatch(r"[0-9A-Za-z-]+", resolution):
                raise ValueError("invalid resolution")
            out_dir = inside(root, str(args.get("out_dir") or "compositions/media"))
            out_dir.mkdir(parents=True, exist_ok=True)
            files = download_zip(f"https://ambientcg.com/get?file={asset}_{resolution}.zip")
            copied = []
            for src in files:
                target = out_dir / src.name
                target.write_bytes(src.read_bytes())
                copied.append(target.relative_to(root).as_posix())
            return text_result(
                f"downloaded {asset} {resolution} from https://ambientcg.com/a/{asset} (CC0)\n"
                + "\n".join(copied)
            )
        if name == "polyhaven_hdri":
            asset = str(args.get("asset") or "").strip()
            resolution = str(args.get("resolution") or "1k").strip().lower()
            if not re.fullmatch(r"[A-Za-z0-9_-]+", asset):
                raise ValueError("asset must be a Poly Haven slug")
            if resolution not in {"1k", "2k", "4k"}:
                raise ValueError("resolution must be 1k, 2k or 4k")
            out_dir = inside(root, str(args.get("out_dir") or "compositions/media"))
            out_dir.mkdir(parents=True, exist_ok=True)
            url = (
                "https://dl.polyhaven.org/file/ph-assets/HDRIs/hdr/"
                f"{resolution}/{asset}_{resolution}.hdr"
            )
            target = out_dir / f"{asset}_{resolution}.hdr"
            fetch(url, target)
            return text_result(
                f"downloaded {target.relative_to(root).as_posix()} from "
                f"https://polyhaven.com/a/{asset} (CC0)"
            )
        if name == "crop_decal":
            color_path = inside(root, str(args.get("color") or ""))
            opacity_path = inside(root, str(args.get("opacity") or ""))
            out_path = inside(root, str(args.get("out") or ""))
            normal_path = args.get("normal")
            normal_out = args.get("normal_out")
            color = load(color_path, "RGB")
            opacity = load(opacity_path, "L")
            if color.size != opacity.size:
                raise ValueError("colour and opacity must be the same size")
            box = str(args.get("box") or "").strip()
            margin = int(args.get("margin") or 6)
            if box:
                parts = [int(float(v.strip())) for v in box.split(",")]
                if len(parts) != 4:
                    raise ValueError("box must be x0,y0,x1,y1")
                x0, y0, x1, y1 = parts
            else:
                mask = opacity.point(lambda v: 255 if v > 24 else 0)
                bounds = mask.getbbox()
                if not bounds:
                    raise ValueError("opacity mask is empty")
                x0, y0, x1, y1 = bounds
                x0 = max(0, x0 - margin)
                y0 = max(0, y0 - margin)
                x1 = min(color.width, x1 + margin)
                y1 = min(color.height, y1 + margin)
            crop = color.crop((x0, y0, x1, y1))
            alpha = opacity.crop((x0, y0, x1, y1))
            rgba = crop.copy()
            rgba.putalpha(alpha)
            out_path.parent.mkdir(parents=True, exist_ok=True)
            rgba.save(out_path)
            message = f"wrote {out_path.relative_to(root).as_posix()} {rgba.width}x{rgba.height}"
            if normal_path and normal_out:
                normal = load(inside(root, str(normal_path)), "RGB").crop((x0, y0, x1, y1))
                npath = inside(root, str(normal_out))
                npath.parent.mkdir(parents=True, exist_ok=True)
                normal.save(npath)
                message += f"\nwrote {npath.relative_to(root).as_posix()} {normal.width}x{normal.height}"
            return text_result(message)
        if name == "pack_orm":
            ao = load(inside(root, str(args.get("ao") or "")), "L")
            rough = load(inside(root, str(args.get("roughness") or "")), "L")
            metal = None
            if args.get("metalness"):
                metal = load(inside(root, str(args["metalness"])), "L")
            if rough.size != ao.size or (metal and metal.size != ao.size):
                raise ValueError("all maps must be the same size")
            if metal is None:
                metal = Image.new("L", ao.size, 0)
            out = Image.merge("RGB", (ao, rough, metal))
            out_path = inside(root, str(args.get("out") or ""))
            out_path.parent.mkdir(parents=True, exist_ok=True)
            out.save(out_path)
            return text_result(
                f"wrote {out_path.relative_to(root).as_posix()} {out.width}x{out.height}: "
                "R=AO, G=roughness, B=metalness"
            )
        if name == "resize_image":
            src = load(inside(root, str(args.get("src") or "")), "RGBA")
            width = int(args.get("width") or 0)
            height = int(args.get("height") or 0)
            if width <= 0 or height <= 0:
                raise ValueError("width and height must be positive")
            out = ImageOps.fit(src, (width, height), method=Image.LANCZOS)
            out_path = inside(root, str(args.get("out") or ""))
            out_path.parent.mkdir(parents=True, exist_ok=True)
            out.save(out_path)
            return text_result(f"wrote {out_path.relative_to(root).as_posix()} {width}x{height}")
        return text_result(f"unknown texture tool {name}", True)
    except Exception as exc:  # noqa: BLE001 - report to the agent
        return text_result(f"{name} failed: {exc}", True)
    finally:
        for path in tmp_files:
            try:
                path.unlink()
            except OSError:
                pass


def respond(msg_id, result=None, error=None) -> None:
    payload = {"jsonrpc": "2.0", "id": msg_id}
    if error is not None:
        payload["error"] = error
    else:
        payload["result"] = result
    sys.stdout.write(json.dumps(payload, ensure_ascii=False) + "\n")
    sys.stdout.flush()


def main() -> None:
    for line in sys.stdin:
        line = line.strip()
        if not line:
            continue
        try:
            msg = json.loads(line)
        except json.JSONDecodeError as exc:
            respond(None, error={"code": -32700, "message": f"parse error: {exc}"})
            continue
        method = msg.get("method")
        msg_id = msg.get("id")
        if method == "initialize":
            respond(
                msg_id,
                {
                    "protocolVersion": msg.get("params", {}).get("protocolVersion", PROTOCOL),
                    "capabilities": {"tools": {}},
                    "serverInfo": SERVER,
                },
            )
        elif method in ("notifications/initialized", "notifications/cancelled"):
            continue
        elif method == "ping":
            respond(msg_id, {})
        elif method == "tools/list":
            respond(msg_id, {"tools": tools()})
        elif method == "tools/call":
            params = msg.get("params") or {}
            respond(msg_id, call(params.get("name") or "", params.get("arguments") or {}))
        else:
            respond(msg_id, error={"code": -32601, "message": f"unknown method {method}"})


if __name__ == "__main__":
    main()
