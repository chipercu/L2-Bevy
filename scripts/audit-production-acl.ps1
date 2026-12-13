$ErrorActionPreference = 'Stop'
Write-Host 'Read-only ACL audit; not an effective access test.'
& whoami
foreach ($name in @('L2_RELEASE_SIGNING_KEY','L2_RELEASE_PUBLIC_KEY','L2_PRODUCTION_STATE','L2_PRODUCTION_STAGE')) {
    $value = [Environment]::GetEnvironmentVariable($name,'User')
    if (!$value) { $value = [Environment]::GetEnvironmentVariable($name) }
    if (!$value) { throw "Missing $name" }
    if ($name -eq 'L2_PRODUCTION_STAGE') { $value = Split-Path $value -Parent }
    Write-Host $name
    & icacls $value
    if ($LASTEXITCODE -ne 0) { throw "ACL audit failed: $name" }
}
Write-Host 'Separate backend account and effective access checks are still required.'
