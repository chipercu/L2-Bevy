# BSP original-world pipeline (experimental)
1. Export editable JSON and BSP1 using legacy/bsp-export.mjs and bsp-bundle.mjs. Preserve UNR.
2. Review exact BSP1 SHA-256, source brush order and explicit affine for every brush. Review JSON: geometrySha256, origin (three UE coordinates), brushes (ordered array of ref, operation union/subtract/intersect, affine: nine row-major matrix values then three UE translation values). Terrain reference origin for current viewer: [-81920,147456,0]. Do not assume identity or raw CsgOper mapping.
3. node tools/l2-world-extractor/legacy/bsp-resolve.mjs editable.json geometry.bsp1 review.json new-review-directory
4. cargo run --example bsp_compile -- geometry.bsp1 new-review-directory/reviewed.bse1 new-review-directory/operations.bin new.bsm1
5. cargo run --example bsp_partition -- new.bsm1 new-chunks 128
6. Compare against original geometry before publishing. Material references and source UV remain intact; actual texture mapping and PBR are not implemented.
The compiler shares the WASM worker core. Direct Rust CLI does not independently verify SHA-256: use the resolver and keep its inputs together. No automatic legacy transform inference, no confirmed original CSG order, no real-map acceptance. Output directories must be new; partial output possible on IO failure.

Generate a review template using `node tools/l2-world-extractor/legacy/bsp-review-template.mjs editable.json geometry.bsp1 new-review.json`. Raw properties and material references are included; null operations and affines intentionally prevent compilation until reviewed. Material entries are inventory only, not runtime bindings. Partitioning now compacts identical position/normal/UV tuples within each material/cell without welding seams. Core CI for previous compiler: #63, decoder #10 passed; new tests pending.

## Material bindings
Fill reviewed material entries with PNG asset-relative paths under world/bsp/textures/, width and height in pixels. Run `node tools/l2-world-extractor/legacy/bsp-material-catalog.mjs review.json assets/world/bsp/materials.bmt1` (new file only). F11/F12 load optional BMT1 before applying geometry; missing catalog or unmapped refs use gray. UV divided by explicit dimensions. Texture repeat sampler, pan, actual image dimension validation, texture load failure fallback, shared material cache and original PBR mapping still pending. Restart/toggle layer after changes. Catalog and texture paths currently starter-world; no real-map validation. Core #64 and decoder #11 passed before this change.

## Collision diagnostics
`cargo run --example bsp_collision -- input.bsm1 0 100 0 0 -1 0 200` builds a bounded median-split BVH and queries the nearest two-sided triangle in local meters. All surfaces included for diagnostics only; production inclusion must be resolved from original brush/surface semantics, not material IDs. No character controller, sweep, physics integration or verified BlockingVolume behavior yet. BMT1 remains diagnostic; shared material pipeline deferred to M1.7.

Collision core now includes vertical capsule AABB broad phase, downward surface query with geometric normal, and CollisionWorld indexed residency (Unknown for missing intersecting chunks). Known applies only to the supplied BSP index, not terrain or other world geometry. Caller must ensure index bounds enclose collision geometry. No capsule narrow phase, sweep, controller or Bevy residency wiring yet. New tests pending.

Static capsule narrow phase now checks segment/triangle closest points, returns contact point, normal and penetration, and exposes indexed world capsule queries with Unknown for missing cells. slide_delta projects motion onto a contact plane only; it is not a controller or sweep. Zero-distance contact normal uses oriented triangle normal as a fallback. No continuous collision detection or runtime wiring; tests pending.

Continuous capsule diagnostics use swept AABB BVH selection and conservative advancement with a distance/speed bound. Initial touching blocks even tangential motion; this is deliberately conservative, not a character controller. World sweep returns Unknown for missing intersecting cells and Unresolved with safe travel fraction for limited motion (local triangle IDs are not global). Floating-point robustness, multi-contact sliding, step-up and runtime integration remain unverified. New tests pending.
