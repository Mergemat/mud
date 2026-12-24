#Requires -Version 7.4
$ErrorActionPreference = 'Stop'
$PSNativeCommandUseErrorActionPreference = $true
$version = & .\build\mud.exe --version
if ($version -notmatch '^\d+\.\d+\.\d+$' -or
    ($env:GITHUB_REF_TYPE -eq 'tag' -and $env:GITHUB_REF_NAME -ne "v$version")) {
    throw "Expected tag v$version, got $env:GITHUB_REF_NAME"
}

$stage = Join-Path $env:RUNNER_TEMP 'stage'
$kit = Join-Path $stage 'MUD'
New-Item -ItemType Directory -Path "$kit\bin", "$kit\libexec", "$kit\skills", kits | Out-Null
Copy-Item scripts\mud.cmd "$kit\bin"
Copy-Item build\mud.exe "$kit\libexec"
Copy-Item -Recurse skills\mud "$kit\skills"
Copy-Item -Recurse host, docs, LICENSE $kit
Move-Item "$env:RUNNER_TEMP\blood" "$kit\toolchain"

$asset = 'MUD-CLI-windows-x64.zip'
$zip = Join-Path $PWD "kits\$asset"
[IO.Compression.ZipFile]::CreateFromDirectory($stage, $zip)
$hash = (Get-FileHash $zip).Hash.ToLowerInvariant()
[IO.File]::WriteAllText("$zip.sha256", "$hash  $asset`n")

# Run outside the checkout, without the CI toolchain or a warm DSP cache.
$install = Join-Path $env:RUNNER_TEMP 'MUD test install'
[IO.Compression.ZipFile]::ExtractToDirectory($zip, $install)
$env:MUD_CACHE_DIR = Join-Path $install 'cache'
$env:PATH = "$install\MUD\bin;$env:PATH"
$plugins = Join-Path $PWD 'tests\plugins'
Push-Location $install
try {
    if ((mud --version) -ne $version) { throw 'CLI version mismatch' }
    if (!(Test-Path MUD\skills\mud\SKILL.md)) { throw 'Missing MUD skill' }
    mud check "$plugins\Prism.mud" "$plugins\Orbit.mud" "$plugins\Neural.mud"
    mud test "$plugins\Prism.mud"
    mud test "$plugins\Orbit.mud"
    mud bench "$plugins\Orbit.mud" --iterations 2000
    mud test MUD\skills\mud\examples\delay.mud
    mud portable "$plugins\Orbit.mud" --out export
    $product = Get-Content export\generated\metadata.json -Raw | ConvertFrom-Json
    if ($product.kernel -notlike 'mud_*.dll' -or !(Test-Path "export\generated\$($product.kernel)")) {
        throw 'Portable DSP library missing'
    }
    mud bootstrap
    mud build "$plugins\Orbit.mud" --out ".\native products" -j 3
    $bundle = '.\native products\Orbit.vst3'
    $module = "$bundle\Contents\x86_64-win"
    if (!(Test-Path "$module\Orbit.vst3") -or !(Test-Path "$module\mud_*.dll") -or
        !(Test-Path '.\native products\Orbit.exe') -or !(Test-Path '.\native products\mud_*.dll')) {
        throw 'Incomplete Windows plugin or standalone application'
    }
    # Rebuild with only the DSP expression changed. The previous DLL must
    # be replaced in both products, even if the C++ wrapper did not change.
    $old = (Get-FileHash "$module\$($product.kernel)").Hash
    Copy-Item -Recurse "$plugins\orbit" .
    (Get-Content "$plugins\Orbit.mud" -Raw).Replace('tanh(x * k)', 'tanh(x * k * 0.9)') |
        Set-Content Orbit.mud -NoNewline
    mud build Orbit.mud --out ".\native products" -j 3
    $updated = (Get-FileHash "out\build\Orbit\generated\$($product.kernel)").Hash
    if ($old -eq $updated -or (Get-FileHash "$module\$($product.kernel)").Hash -ne $updated -or
        (Get-FileHash "native products\$($product.kernel)").Hash -ne $updated) {
        throw 'Stale DSP after incremental build'
    }
    New-Item -ItemType Directory scanned | Out-Null
    Move-Item $bundle scanned
    mud validate Orbit.mud --dist scanned
    if ($LASTEXITCODE -ne 0) { throw 'VST3 validation failed' }
    mud init .\Projects\Glow
    mud check .\Projects\Glow\Sound.mud
    mud ui "$plugins\Prism.mud" --out .\out\editor.html
    if (!(Test-Path .\out\editor.html)) { throw 'Missing editor preview' }
} finally {
    Pop-Location
}
