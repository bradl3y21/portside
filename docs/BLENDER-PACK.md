# Blender 5.2 Documentation Pack

Status: **installed and validated**, 2026-12-01

## What is installed

`%LOCALAPPDATA%\llm-client\docs\blender-5.2` — official Blender 5.2 Python API:

- 2,149 pages converted from `blender_python_reference_5_2.zip`
- 9.3 MB `docs.jsonl`, `manifest.json`
- source: <https://docs.blender.org/api/5.2/>

`%LOCALAPPDATA%\llm-client\docs\blender-modules-5.2` — installed internal
modules:

- 180 entries from `bpy_extras`, `bl_keymap_utils`, `bpy`, `bpy_types.py`
- 0.4 MB
- covers helpers missing from the public API reference, including
  `bpy_extras.keyconfig_utils.addon_keymap_register`

## Rebuild the official pack

```powershell
# downloads if no local zip is supplied
python tools/import_blender_docs.py --download

# or use the already downloaded archive
python tools/import_blender_docs.py --zip "$env:LOCALAPPDATA\Temp\opencode\blender_python_reference_5_2.zip"
```

The importer strips Sphinx navigation, keeps the article/main content, skips
`genindex` pages, and adds `tools/blender_5_2_gotchas.md` as a curated guide
(Matrix indexing, boolean modifier creation, `bound_box`, keymap 3-tuples,
`_MT_` pie names, `register_tool`).

## Rebuild the modules pack

```powershell
python tools/import_blender_modules.py
```

It reads the installed Blender at:

```text
C:\Program Files\Blender Foundation\Blender 5.2\5.2\scripts\modules
```

and splits `bpy_extras`, `bl_keymap_utils` and `bpy` source at top-level
classes/functions.

## Smoke queries

```text
Object.bound_box
addon_keymap_register
WorkSpaceTool
register_tool
```

Expected results:

- `Object.bound_box` → curated gotchas and official `bpy.types.Object`
- `addon_keymap_register` → `blender-modules-5.2/bpy_extras/keyconfig_utils.py`
- `WorkSpaceTool` → `blender-5.2/bpy.types.WorkSpaceTool`

The ignored Rust smoke test:

```powershell
cargo test real_blender_pack_smoke -- --ignored --nocapture
```

## Notes

- Packs are loaded once per app process. Rebuilding a pack requires an app
  restart.
- The official HTML bundle is local and read-only. Redistribution needs a
  license review; this installation is for local use.
- The modules pack is generated from the installed Blender source (GPL); keep it
  local unless the license review says otherwise.
- Web search remains the fallback for APIs outside the installed packs.
