# Build workflow

Development: web-dev, incremental, no LTO, 16 codegen units; dependencies opt-level 3. Release unchanged. Cargo determines freshness; SHA256 of built WASM plus profile and bindgen version determines regeneration. No automatic hot reload. Native tests are explicit. Existing HTTPS settings unchanged. PowerShell/Rust execution not verified in authoring environment. First web-dev build may be slow.
