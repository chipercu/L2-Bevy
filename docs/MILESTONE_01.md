# M1 — World Reconstruction Prototype

Deliver browser WebGPU/WASM viewer of one and then adjacent Salvation regions, free camera, correct source coordinates and terrain, static GLB placement, streaming/LOD, vegetation and PBR. The current viewer loads two adjacent reference heightfields and their material arrays. Preserve desktop test path.

M1.0 audit toolchain, source data and WebGPU spike. M1.1 coordinate mapper, manifests, custom assets. M1.2 exact reference mesh and height queries. M1.3 chunk streaming and LOD/seams. M1.4 GPU terrain prototype compared against reference. M1.5 GLB placement/shared handles/LOD. M1.6 vegetation per VEGETATION_ENGINE.md. M1.7 materials and lighting. M1.8 browser performance. M1.9 acceptance.

Browser: wasm32-unknown-unknown, feature webgpu, wasm-bindgen matching lockfile, HTTP localhost/HTTPS, application/wasm MIME, CORS, navigator.gpu and adapter check, meaningful errors/device loss. Example cargo build --target wasm32-unknown-unknown --release --features webgpu; verify actual features and output before binding. No WebGL fallback assumed.

Debug UI: FPS/frame time, L2/world/local coords, region/chunk, streaming counts, LOD/triangles, asset counts, estimated memory, vegetation counters; keyboard and browser controls.

Tests: coordinates roundtrip/negative/axis/origin; decoder malformed and valid fixture; height interpolation and OOB; neighbor/border; deterministic importer; load/evict/reload, teleport stale requests, 404/corrupt, origin shift; browser 30min stress. Visual compare against source renderer and static placements. No sustained memory growth. Provisional targets on agreed desktop GPU/network: 1080p 60FPS, P95 <=25ms, ordinary streaming CPU <=2ms, spikes <=50ms, first load <=5s. No unapproved height loss. Record hardware, browser and scene; targets not measured. M1 scope expanded, estimate pending.

## Обязательное расширение приёмки
Mobile-first и Original World Visual Fidelity по MASTER_PLAN.md, MOBILE_RENDERING.md и VEGETATION_ENGINE.md. Первый регион проверять на реальном смартфоне. M1.6 включает original species/placements, registry, basic tree impostors и overdraw tests. M1.9 требует Android/iOS и desktop, 30–60 минут устойчивой работы, согласованные FPS/quality/memory targets, сравнение оригинального мира. Числа предварительные; не заявлять выполнение без измерений.
