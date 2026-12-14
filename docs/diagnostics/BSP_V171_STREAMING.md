# V171 diagnostic streaming acceptance

Not production accepted. V156–171 require local compilation and tests.

1. Pull dev with `git pull --ff-only origin dev`.
2. Run `cargo test --lib bsp::`.
3. Run `cargo check --target wasm32-unknown-unknown --bin l2-bevy`.
4. Generate a fresh diagnostic output:

```powershell
.\scripts\bsp-compile-diagnostic.ps1 -Bundle ".\bsp-17_22-diagnostic" -Output ".\bsp-diagnostic-cap78-v171" -ReviewedCap ".\docs\diagnostics\17_22-brush78-cap.txt" -Budget 100000000 -VisualPreview
```

The strict precision gate may still fail. Require diagnostic-chunks/DIAGNOSTIC_ONLY.txt and index.bsi1 before testing. Back up any existing assets/world/bsp/chunks directory before copying the diagnostic package there; never overwrite production assets. Run L2 - Run Client. Disable F2 before enabling F12. Check residency counters, then spawn J above resident BSP ground. Move with arrows across chunk boundaries, check wall collision, unloading and reloading, and F12 cleanup. Terrain and surface collision policy are not integrated in J. Restore previous assets after testing. Record compiler errors and runtime logs. No acceptance without owner evidence.
