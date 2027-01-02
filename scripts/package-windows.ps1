#Requires -Version 7.4
param(
    [switch]$SkipArchive
)
$ErrorActionPreference = 'Stop'
$PSNativeCommandUseErrorActionPreference = $true
$version = & .\build\mud.exe --version
if ($version -notmatch '^\d+\.\d+\.\d+$' -or
    ($env:GITHUB_REF_TYPE -eq 'tag' -and $env:GITHUB_REF_NAME -ne "v$version")) {
    throw "Expected tag v$version, got $env:GITHUB_REF_NAME"
}

$stage = Join-Path $env:RUNNER_TEMP 'stage'
$kit = Join-Path $stage 'MUD'
Remove-Item -Recurse -Force $stage -ErrorAction SilentlyContinue
New-Item -ItemType Directory -Path "$kit\bin", "$kit\libexec", "$kit\lib", "$kit\skills" | Out-Null
Copy-Item scripts\mud.cmd "$kit\bin"
Copy-Item build\mud.exe, build\mud-naga.exe "$kit\libexec"
node scripts/naga-notices.mjs "$kit\NAGA-NOTICES.txt"
Copy-Item -Recurse pkg\mud "$kit\lib\mud"
Copy-Item -Recurse pkg\mud_core "$kit\lib\mud_core"
Copy-Item -Recurse pkg\mud_plugin "$kit\lib\mud_plugin"
Copy-Item -Recurse pkg\mud_ui "$kit\lib\mud_ui"
Remove-Item "$kit\lib\mud\src\*_tests.blood", "$kit\lib\mud_core\src\*_tests.blood", "$kit\lib\mud_plugin\src\*_tests.blood", "$kit\lib\mud_ui\src\*_tests.blood" -ErrorAction SilentlyContinue
Copy-Item -Recurse skills\mud "$kit\skills"
Copy-Item -Recurse host, docs, LICENSE $kit
cmake "-DMUD_SDK=$kit/sdk" -P scripts/desktop-sdk.cmake
Copy-Item -Recurse "$env:RUNNER_TEMP\blood" "$kit\toolchain"

# Run outside the checkout, without the CI toolchain or a warm DSP cache.
$install = Join-Path $env:RUNNER_TEMP 'MUD test install'
Remove-Item -Recurse -Force $install -ErrorAction SilentlyContinue
if ($SkipArchive) {
    New-Item -ItemType Directory -Path $install | Out-Null
    Move-Item $kit "$install\MUD"
} else {
    New-Item -ItemType Directory -Force -Path kits | Out-Null
    $asset = 'MUD-CLI-windows-x64.zip'
    $zip = Join-Path $PWD "kits\$asset"
    Remove-Item -Force $zip, "$zip.sha256" -ErrorAction SilentlyContinue
    [IO.Compression.ZipFile]::CreateFromDirectory($stage, $zip)
    $hash = (Get-FileHash $zip).Hash.ToLowerInvariant()
    [IO.File]::WriteAllText("$zip.sha256", "$hash  $asset`n")
    [IO.Compression.ZipFile]::ExtractToDirectory($zip, $install)
}
$savedPath = $env:PATH
$savedBloodCache = $env:BLOOD_CACHE_DIR
$savedMudCache = $env:MUD_CACHE_DIR
$savedSdkArchives = $env:MUD_SDK_ARCHIVES
$env:MUD_CACHE_DIR = Join-Path $install 'cache'
$env:BLOOD_CACHE_DIR = Join-Path $install 'ambient-blood-cache'
Remove-Item Env:BLOOD_BIN, Env:MUD_SDK_ARCHIVES -ErrorAction SilentlyContinue
$bloodBinDir = Join-Path $env:RUNNER_TEMP 'blood\bin'
$filteredPath = ($env:PATH -split ';' | Where-Object { $_ -and ($_ -ine $bloodBinDir) }) -join ';'
$env:PATH = "$install\MUD\bin;$filteredPath"
$buildJobs = if ($env:CMAKE_BUILD_PARALLEL_LEVEL -match '^\d+$' -and [int]$env:CMAKE_BUILD_PARALLEL_LEVEL -gt 0) {
    [int]$env:CMAKE_BUILD_PARALLEL_LEVEL
} elseif ($env:NUMBER_OF_PROCESSORS -match '^\d+$') {
    [int]$env:NUMBER_OF_PROCESSORS
} else {
    4
}
$examples = Join-Path $install 'MUD\skills\mud\examples'
Push-Location $install
try {
    if ((mud --version) -ne $version) { throw 'CLI version mismatch' }
    if (!(Test-Path MUD\skills\mud\SKILL.md)) { throw 'Missing MUD skill' }
    mud check "$examples\delay.blood" "$examples\saturator.blood" "$examples\spectral_gate.blood"
    mud test "$examples\delay.blood"
    mud test "$examples\saturator.blood"
    mud bench "$examples\saturator.blood" --iterations 2000
    mud build --portable "$examples\saturator.blood" --out export
    if ((Test-Path "$env:BLOOD_CACHE_DIR\v1\ws") -or
        (Get-ChildItem -Force -Directory $env:MUD_CACHE_DIR -Filter '.kernel.*')) {
        throw 'Compiler workspace survived DSP build'
    }
    $product = Get-Content export\generated\metadata.json -Raw | ConvertFrom-Json
    if ($product.kernel -notlike 'mud_*.dll' -or !(Test-Path "export\generated\$($product.kernel)")) {
        throw 'Portable DSP library missing'
    }
    if (!(Test-Path 'MUD\sdk\clap\include\clap\clap.h') -or !(Test-Path 'MUD\sdk\clap-wrapper\CMakeLists.txt') -or !(Test-Path 'MUD\sdk\pluginval\pluginval.exe')) {
        throw 'Incomplete desktop SDK'
    }
    mud build "$examples\saturator.blood" --out ".\native products" -j $buildJobs
    $bundle = '.\native products\Saturator.vst3'
    $module = "$bundle\Contents\x86_64-win"
    if (!(Test-Path "$module\Saturator.vst3") -or !(Test-Path "$module\mud_*.dll") -or
        !(Test-Path '.\native products\Saturator.clap') -or
        !(Test-Path '.\native products\Saturator.exe') -or !(Test-Path '.\native products\mud_*.dll')) {
        throw 'Incomplete Windows plugin or standalone application'
    }
    # Rebuild with only the DSP expression changed. The previous DLL must
    # be replaced in both products, even if the C++ wrapper did not change.
    $old = (Get-FileHash "$module\$($product.kernel)").Hash
    (Get-Content "$examples\saturator.blood" -Raw).Replace('dry_l * drive + off', 'dry_l * drive * 0.9 + off') |
        Set-Content Saturator.blood -NoNewline
    mud build Saturator.blood --out ".\native products" -j $buildJobs
    $updated = (Get-FileHash "out\build\Saturator\generated\$($product.kernel)").Hash
    if ($old -eq $updated -or (Get-FileHash "$module\$($product.kernel)").Hash -ne $updated -or
        (Get-FileHash "native products\$($product.kernel)").Hash -ne $updated) {
        throw 'Stale DSP after incremental build'
    }
    New-Item -ItemType Directory scanned | Out-Null
    Move-Item '.\native products\Saturator.clap' scanned
    Copy-Item ".\native products\$($product.kernel)" scanned
    Move-Item $bundle scanned
    # Exercise the relocated CLAP and VST3 bundles once without rebuilding them.
    $probe = if (Test-Path 'out\build\Saturator\mud-clap-probe.exe') {
        'out\build\Saturator\mud-clap-probe.exe'
    } else {
        'out\build\Saturator\Release\mud-clap-probe.exe'
    }
    & $probe (Resolve-Path 'scanned\Saturator.clap').Path
    if ($LASTEXITCODE -ne 0) { throw 'CLAP smoke probe failed' }
    & .\MUD\sdk\pluginval\pluginval.exe --strictness-level 5 --validate (Resolve-Path 'scanned\Saturator.vst3').Path
    if ($LASTEXITCODE -ne 0) { throw 'VST3 validation failed' }
    mud new .\Projects\Glow
    mud check .\Projects\Glow\src\plugin.blood
    if (!(Test-Path .\out\build\Saturator\generated\editor.json)) { throw 'Missing native editor' }
} finally {
    Pop-Location
    $env:PATH = $savedPath
    if ($null -ne $savedBloodCache) { $env:BLOOD_CACHE_DIR = $savedBloodCache } else { Remove-Item Env:BLOOD_CACHE_DIR -ErrorAction SilentlyContinue }
    if ($null -ne $savedMudCache) { $env:MUD_CACHE_DIR = $savedMudCache } else { Remove-Item Env:MUD_CACHE_DIR -ErrorAction SilentlyContinue }
    if ($null -ne $savedSdkArchives) { $env:MUD_SDK_ARCHIVES = $savedSdkArchives } else { Remove-Item Env:MUD_SDK_ARCHIVES -ErrorAction SilentlyContinue }
}
