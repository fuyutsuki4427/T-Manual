param(
    [switch]$SkipBuild,
    [switch]$CleanLegacy
)

$ErrorActionPreference = 'Stop'
$OutputEncoding = [Console]::OutputEncoding = [Text.UTF8Encoding]::new($false)

$RepoRoot = (Resolve-Path (Join-Path $PSScriptRoot '..')).Path
$TauriConfPath = Join-Path $RepoRoot 'src-tauri\tauri.conf.json'
$TauriConf = Get-Content -Path $TauriConfPath -Raw -Encoding utf8 | ConvertFrom-Json
$Version = if ($TauriConf.version) { [string]$TauriConf.version } else { '0.1.0' }

$BuiltExe = Join-Path $RepoRoot 'src-tauri\target\release\t-manual.exe'
$GuideSource = Join-Path $RepoRoot 'docs\PORTABLE_GUIDE.txt'
$ReleaseRoot = Join-Path $RepoRoot 'release'
$PortableDir = Join-Path $ReleaseRoot 'portable'
$ZipPath = Join-Path $ReleaseRoot "T-Manual-v$Version-win10-portable.zip"

if (-not $SkipBuild) {
    Write-Host "[1/4] Building offline portable binary (v$Version)..." -ForegroundColor Cyan
    Push-Location $RepoRoot
    try {
        $env:CARGO_NET_OFFLINE = 'true'
        & pnpm build:portable
        if ($LASTEXITCODE -ne 0) {
            throw "pnpm build:portable failed with exit code $LASTEXITCODE"
        }
    } finally {
        Pop-Location
    }
}

if (-not (Test-Path -LiteralPath $BuiltExe)) {
    throw "Built executable not found at $BuiltExe"
}

if ($CleanLegacy -and (Test-Path -LiteralPath $ReleaseRoot)) {
    Write-Host "[2/4] Cleaning legacy release artifacts..." -ForegroundColor Cyan
    Get-ChildItem -LiteralPath $ReleaseRoot -Force | Where-Object {
        $_.Name -ne 'portable' -and $_.FullName -ne $ZipPath
    } | ForEach-Object {
        $dataSub = Join-Path $_.FullName 'data'
        if ($_.PSIsContainer -and (Test-Path -LiteralPath $dataSub)) {
            $nonEmpty = Get-ChildItem -LiteralPath $dataSub -Force -ErrorAction SilentlyContinue
            if ($nonEmpty) {
                Write-Warning "Skipping legacy folder with non-empty data/: $($_.FullName)"
                return
            }
        }
        Remove-Item -LiteralPath $_.FullName -Recurse -Force
        Write-Host "  Removed legacy artifact: $($_.Name)" -ForegroundColor DarkGray
    }
}

Write-Host "[3/4] Refreshing canonical portable directory: $PortableDir" -ForegroundColor Cyan
New-Item -ItemType Directory -Path $PortableDir -Force | Out-Null

# Preserve $PortableDir\data if it exists; only refresh executable and guide
$TargetExe = Join-Path $PortableDir 'T-Manual.exe'
Copy-Item -LiteralPath $BuiltExe -Destination $TargetExe -Force

if (Test-Path -LiteralPath $GuideSource) {
    $TargetGuide = Join-Path $PortableDir '使用说明.txt'
    $guideContent = Get-Content -Path $GuideSource -Raw -Encoding utf8
    [System.IO.File]::WriteAllText($TargetGuide, $guideContent, [System.Text.UTF8Encoding]::new($false))
}

Write-Host "[4/4] Packaging clean distributable ZIP (excluding data/): $ZipPath" -ForegroundColor Cyan
if (Test-Path -LiteralPath $ZipPath) {
    Remove-Item -LiteralPath $ZipPath -Force
}

$StagingZipDir = Join-Path ([System.IO.Path]::GetTempPath()) ("t-manual-zip-" + [System.Guid]::NewGuid().ToString('N'))
$InnerFolder = Join-Path $StagingZipDir "T-Manual-v$Version"
New-Item -ItemType Directory -Path $InnerFolder -Force | Out-Null
try {
    Copy-Item -LiteralPath $TargetExe -Destination (Join-Path $InnerFolder 'T-Manual.exe') -Force
    $TargetGuide = Join-Path $PortableDir '使用说明.txt'
    if (Test-Path -LiteralPath $TargetGuide) {
        Copy-Item -LiteralPath $TargetGuide -Destination (Join-Path $InnerFolder '使用说明.txt') -Force
    }
    Compress-Archive -Path $InnerFolder -DestinationPath $ZipPath -CompressionLevel Optimal -Force
} finally {
    if (Test-Path -LiteralPath $StagingZipDir) {
        Remove-Item -LiteralPath $StagingZipDir -Recurse -Force
    }
}

$exeInfo = Get-Item -LiteralPath $TargetExe
$zipInfo = Get-Item -LiteralPath $ZipPath
Write-Host ""
Write-Host "Portable refresh completed!" -ForegroundColor Green
Write-Host ("  Portable Dir : {0}" -f $PortableDir)
Write-Host ("  Executable   : {0} ({1:N2} MB)" -f $exeInfo.FullName, ($exeInfo.Length / 1MB))
Write-Host ("  ZIP Archive  : {0} ({1:N2} MB)" -f $zipInfo.FullName, ($zipInfo.Length / 1MB))
