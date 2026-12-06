$ErrorActionPreference = 'Stop'
# Fixed tool versions and independently recorded release-asset SHA256 digests.
$tools = @(
 @{Name='cargo-deny'; Url='https://github.com/EmbarkStudios/cargo-deny/releases/download/0.22.3/cargo-deny-0.22.3-x86_64-pc-windows-msvc.tar.gz'; Hash='244ce1116e926a0c16dec32fffcaac92f6580c14768c8609c3be6861291d724c'},
 @{Name='cargo-about'; Url='https://github.com/EmbarkStudios/cargo-about/releases/download/0.9.3/cargo-about-0.9.3-x86_64-pc-windows-msvc.tar.gz'; Hash='9e2942533ef1c592c4a70bdb384cae1550a3f5fc9ae40379b6662e3d2f16fe02'},
 @{Name='cargo-cyclonedx'; Url='https://github.com/CycloneDX/cyclonedx-rust-cargo/releases/download/cargo-cyclonedx-0.5.10/cargo-cyclonedx-x86_64-pc-windows-msvc.zip'; Hash='b0cdf58875a4b3c83e13fbea19eb6a85d63498aeab90f50456179173c370b3ce'}
)
$bin = Join-Path $env:RUNNER_TEMP 'license-tools'
New-Item -ItemType Directory -Force $bin | Out-Null
foreach ($tool in $tools) {
 $archive = Join-Path $bin ([IO.Path]::GetFileName($tool.Url))
 Invoke-WebRequest -Uri $tool.Url -OutFile $archive
 if ((Get-FileHash $archive -Algorithm SHA256).Hash.ToLowerInvariant() -ne $tool.Hash) { throw "Tool checksum mismatch: $($tool.Name)" }
 $dir = Join-Path $bin $tool.Name
 New-Item -ItemType Directory -Force $dir | Out-Null
 if ($archive.EndsWith('.zip')) { Expand-Archive -Path $archive -DestinationPath $dir -Force }
 else { tar -xzf $archive -C $dir; if ($LASTEXITCODE -ne 0) { throw 'Tool extraction failed' } }
 $exe = Get-ChildItem $dir -Recurse -File -Filter "$($tool.Name).exe" | Select-Object -First 1
 if (-not $exe) { throw "Tool executable missing: $($tool.Name)" }
 Copy-Item $exe.FullName (Join-Path $bin "$($tool.Name).exe") -Force
}
$env:PATH = "$bin;$env:PATH"
function Assert-Native([string]$step) { if ($LASTEXITCODE -ne 0) { throw "$step failed (exit $LASTEXITCODE)" } }
New-Item -ItemType Directory -Force compliance | Out-Null
# Resolve exactly once; every later compilation and audit uses this same lockfile.
if (-not (Test-Path Cargo.lock)) {
 cargo generate-lockfile
 Assert-Native 'Cargo lockfile'
}
Copy-Item Cargo.lock compliance/Cargo.lock
cargo fetch --locked --target x86_64-pc-windows-msvc
Assert-Native 'Cargo fetch'
cargo deny --locked check licenses
Assert-Native 'License policy'
cargo about generate --locked --fail -o compliance/THIRD_PARTY_LICENSES.html about.hbs
Assert-Native 'License notices'
cargo cyclonedx --target x86_64-pc-windows-msvc --format json --spec-version 1.5 --override-filename SBOM
Assert-Native 'CycloneDX SBOM'
$bom = Get-ChildItem . -File | Where-Object { $_.Name -match '^SBOM.*\.json$' } | Select-Object -First 1
if (-not $bom) { throw 'CycloneDX output not found' }
Copy-Item $bom.FullName compliance/SBOM.cdx.json
$parsed = Get-Content compliance/SBOM.cdx.json -Raw | ConvertFrom-Json
if ($parsed.bomFormat -ne 'CycloneDX' -or -not $parsed.components) { throw 'Invalid SBOM' }
Copy-Item Cargo.lock compliance/Cargo.lock
cargo tree --locked --target x86_64-pc-windows-msvc --edges normal,build --prefix none | Set-Content -Encoding utf8 compliance/windows-dependency-tree.txt
Assert-Native 'Dependency inventory'
if (-not (Test-Path compliance/THIRD_PARTY_LICENSES.html)) { throw 'License notices missing' }
