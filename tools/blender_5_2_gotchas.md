# Blender 5.2 API gotchas — Portside verified

These are notes from a real BoxCutter-style addon on Blender 5.2.2 LTS. They
supplement the generated API reference; they are not a substitute for it.

## `mathutils.Matrix`

Tuple indexing is not supported:

```python
mat[0, 0] = 1.0        # TypeError: matrix indices must be integers, not tuple
```

Use nested indexing or construct the matrix from rows:

```python
mat[0][0] = 1.0
# or
mat = Matrix((
    (xx, yx, zx, tx),
    (xy, yy, zy, ty),
    (xz, yz, zz, tz),
    (0.0, 0.0, 0.0, 1.0),
))
```

When a mesh is already unit-sized, the world matrix should carry the extents.
Do not scale the mesh and the matrix by the same extents, or the cutter will be
twice as large.

## Boolean modifiers

`ObjectModifiers.new()` requires the modifier type, and `type` is read-only
after creation:

```python
mod = obj.modifiers.new("BoxCutter", 'BOOLEAN')
mod.operation = 'DIFFERENCE'
# do not assign mod.type
```

## Bounding boxes

`Object.bound_box` is the array of eight object-space corners. It is not
`bounding_box`. Transform the corners by `matrix_world` for world-space bounds:

```python
corners = [obj.matrix_world @ Vector(c) for c in obj.bound_box]
```

## Keymaps

Blender 5.2 keymap data expects three-tuples, not the old two-tuple shape:

```python
(km_name, {"keymap": [
    ("boxcutter.modal", "LEFTMOUSE", "PRESS"),
]})
```

A two-tuple produces `ValueError: not enough values to unpack (expected 3, got 2)`.

## Menus and pies

A menu or pie `bl_idname` must contain `_MT_`:

```python
bl_idname = "BOXCUTTER_MT_pie"
```

`bpy.utils.register_class` is for operators, menus and headers.
`WorkSpaceTool` is registered with `bpy.utils.register_tool`, not
`register_class`.
