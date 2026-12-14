# Reviewed cap: offline acceptance gate

Experimental only. No automatic cap, role change, source mutation or publication. Positive volume and paired edges do not prove absence of self-intersections.

From repository root in PowerShell, on dev:

```powershell
git pull --ff-only origin dev
rustc --edition=2024 --test tools/bsp-compile-mixed.rs -o "$env:TEMP/bsp-cap-tests.exe"
if ($LASTEXITCODE -ne 0) { throw 'Build failed' }
& "$env:TEMP/bsp-cap-tests.exe"
if ($LASTEXITCODE -ne 0) { throw 'Tests failed' }
rustc -O --edition=2024 tools/bsp-compile-mixed.rs -o "$env:TEMP/bsp-inspect.exe"
if ($LASTEXITCODE -ne 0) { throw 'Build failed' }
$bundle = Read-Host 'Path to existing 17_22 bundle'
& "$env:TEMP/bsp-inspect.exe" --inspect-brush (Join-Path $bundle 'geometry.bsp1') 78 2>&1 | Tee-Object "$env:TEMP/brush78.txt"
```

Return test failures or brush78.txt and prior resolved operation/role evidence. Do not construct a descriptor until source intent and material are reviewed. Descriptor is 13 whitespace-separated fields: brush_ref polygon_index material_ref flags base_x base_y base_z U_x U_y U_z V_x V_y V_z. Coordinates and texture gradients are raw brush-local UE source units, not Bevy meters. Normal is derived. Use a new output directory and -ReviewedCap only after review; no Resume or checkpoints in this mode. A successful experimental build is not collision or visual acceptance.
