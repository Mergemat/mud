# Image and Mesh layers

Place a local PNG or Wavefront OBJ in the view folder. The compiler resolves
`src` relative to the MUDX file that defines the layer and tracks the file
as a build dependency. Both the native editor and offline player embed the
result. Neither needs the original files at runtime.

```tsx
function update(c: Canvas2D) {
    c.uniform(0, c.get(params.turn) * 1.57079633);
}
function draw(c: Canvas2D) {}

export default function View() {
    return <Panel width={320} height={180} background="#15181e">
        <Image src="bands.png" width={160} height={180} fit="contain" rotateSlot={0}/>
        <Mesh src="crystal.obj" x={160} width={160} height={180}
            color="#66bfff" rotateX={0.35} rotateYSlot={0} perspective={0.55}/>
        <Canvas width={1} height={1} onFrame={update} onDraw={draw}/>
        <Drag width={320} height={180} bind={params.turn}/>
    </Panel>;
}
```

Here a `turn` parameter in 0..1 rotates both layers by up to a quarter
turn. Use literal props alone for a static view. The complete
[Facet example](../verification/assets/View.mudx) also changes the light.

## Placement and controls

Both elements require `src`, `width` and `height`. Normal layout rules
position their rectangles. The renderer clips each layer to its rectangle
and draws in declaration order. Place a Drag or Canvas over the artwork
to accept input.

| Property | Default | Effect |
| --- | --- | --- |
| `offsetX`, `offsetY` | 0, 0 | Move the center right and down in logical pixels after rotation. |
| `rotate` | 0 | Rotate clockwise about the center, in radians. |
| `scale` | 1 | Uniform zoom from 0 to 32. Zero hides the layer. |
| `opacity` | 1 | Layer alpha from 0 to 1, multiplied by the image or color alpha. |
| Image `fit` | `contain` | Preserve aspect ratio and fit inside the bounds. `cover` fills and crops. `stretch` fits each axis independently. |
| Mesh `color` | `#ffffff` | Base material in #RRGGBB or #RRGGBBAA. |
| Mesh `rotateX`, `rotateY` | 0, 0 | Right-handed rotations in radians, applied in X then Y order before `rotate`. |
| Mesh `depth` | 1 | Multiply local Z by 0 to 8 before rotating. Zero flattens the model. |
| Mesh `perspective` | 0.32 | Projection strength from 0 (orthographic) to 0.9. |
| Mesh `lightX`, `lightY`, `lightZ` | −0.45, 0.7, 1 | Direction toward a distant light in camera space. A zero vector leaves only ambient light. |
| Mesh `ambient` | 0.22 | Minimum brightness from 0 to 1. Use 1 for an unlit silhouette. |

Every numeric property in the table accepts a corresponding slot prop,
such as `scaleSlot={5}` or `lightXSlot={63}`. The selected value replaces
the literal. Slots are shared within the editor, initially zero, and
numbered 0 through 63. Write them with `c.uniform(index, value)` in
`onFrame` or an input handler. The renderer clamps values to the table
ranges and bounds angles, offsets and light components to ±65536.

## Geometry and limits

- OBJ supports `v x y z`, faces with one-based or negative relative indices,
  and the usual slash forms (`v/t`, `v//n`, `v/t/n`). Define vertices before
  their faces. Use triangles or convex polygons, which are triangulated
  as a fan. Triangulate concave faces before export. Normals, UVs,
  smoothing groups, names and material directives are ignored. No material
  files are opened.
- The compiler centers the bounding box and scales the most distant vertex
  to half the smaller layer dimension. Positive X points right, Y up and Z
  toward the viewer. Each face uses its geometric normal, oriented toward
  the viewer, for flat diffuse lighting. A depth buffer selects the nearest
  surface per sample, even where faces intersect. Alpha composites this
  surface over previous layers. Separate meshes have independent depth buffers.
- Each source file must fit in 2 MiB. PNGs allow up to 4096 per side and
  4,194,304 pixels total. The compiler decodes the first frame and embeds
  a normalized PNG. OBJ allows 8192 vertices, coordinates within ±1e12
  and 4096 triangles after triangulation.
- Assets share the 2 MiB expanded props budget. Each image is charged at
  least 64 KiB or one byte per eight pixels, whichever is larger. Meshes
  cost at least 128 KiB. Larger encoded payloads are charged at actual size.
  Meshes cache the last rendered pose. The software rasterizer supersamples
  up to 2× per axis, reducing resolution for large layers or high overdraw.

## Integration contract

- `src/view.rs` declares `mod assets;`. Only Shader sends `src` to the shader
  loader. After converting props to JSON the scene calls
  `assets::embed(&mut self.assets, at, tag, &mut value, &mut self.bytes)?;`.
  Its arguments are `&mut source::Assets<'_>`, `source::Cursor<'_>`, `&str`,
  `&mut serde_json::Value` and `&mut usize`. The result is `anyhow::Result<()>`.
  It ignores other tags and replaces `src` with `png` (base64) or `vertices`
  and `triangles` (flat xyz and zero-based index arrays).
- `schema::allowed` uses `assets::IMAGE_PROPS` and `assets::MESH_PROPS`.
  Require `src` on both. Delegate additional scalar validation to
  `assets::valid(key: &str, value: &Scalar) -> bool`. Keep the numeric keys,
  slot variants and string choices in `ui/scene.d.ts` in sync with the table.
- Include `host/NativeAssets.hpp` in both HOST and PORTABLE in `src/sdk.rs`.
  NativeEditor includes the header outside its namespace. Each asset
  SceneNode owns a `std::unique_ptr<NativeAsset>` constructed with
  `std::make_unique<NativeAsset>(n, ink)`. Call `asset->draw(g, bounds, uniforms)`
  with the editor's `const std::array<float, 64>&` and repaint on uniform changes.
- `src/product.rs` embeds `ui/assets.js` before scene.js when either tag
  appears. In the translated, saved context of the scene loop, use
  `draw = window.MUDAsset(n, ctx, invalidate, uniforms)` with the live
  Float32Array. The image load callback requests a repaint.

## Verification

Run `cargo test --locked` and, on macOS with MUD's existing native and web
tools, `node verification/assets/check.cjs`. The fixture builds local products
in `.tools/mud-assets`, validates both plugin formats and the offline player,
and compares color samples at two parameter settings in a captured VST3,
WebKit and Chromium. Intersecting triangles exercise per-pixel depth.
