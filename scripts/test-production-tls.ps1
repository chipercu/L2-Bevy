$ErrorActionPreference = 'Stop'
$r = Invoke-WebRequest -Uri 'https://localhost:8443/' -UseBasicParsing -TimeoutSec 15
if ($r.StatusCode -ne 200) { throw 'Unexpected HTTPS status' }
foreach ($name in @('Content-Security-Policy','Cross-Origin-Opener-Policy','Cross-Origin-Embedder-Policy','Cross-Origin-Resource-Policy','X-L2-Release-Sequence')) {
    if (!$r.Headers[$name]) { throw "Missing header: $name" }
}
if ($r.Headers['Cross-Origin-Opener-Policy'] -ne 'same-origin' -or $r.Headers['Cross-Origin-Embedder-Policy'] -ne 'require-corp' -or $r.Headers['Cross-Origin-Resource-Policy'] -ne 'same-origin') { throw 'Isolation header mismatch' }
if ($r.Headers['Content-Security-Policy'] -notmatch "script-src-attr 'none'" -or $r.Headers['Content-Security-Policy'] -notmatch "'nonce-[A-Za-z0-9+/=]+'") { throw 'Strict CSP missing' }
Write-Host "HTTPS headers verified; release $($r.Headers['X-L2-Release-Sequence']). Browser acceptance still required."
