$ErrorActionPreference = "Stop"
$OutputEncoding = [Console]::OutputEncoding = [Text.UTF8Encoding]::new($false)

$pocDir = Split-Path -Parent $MyInvocation.MyCommand.Path
$srcFile = Join-Path $pocDir "src\Program.cs"
$distDir = Join-Path $pocDir "dist"
$addonSrc = Join-Path $pocDir "wps-addon"
$addonDst = Join-Path $distDir "wps-addon"
$exeOut = Join-Path $distDir "TManual-POC.exe"
$zipOut = Join-Path $pocDir "TManual-POC-win10.zip"

$csc = "C:\Windows\Microsoft.NET\Framework64\v4.0.30319\csc.exe"
if (-not (Test-Path $csc)) {
    throw "csc.exe not found at $csc"
}

if (Test-Path $distDir) { Remove-Item $distDir -Recurse -Force }
New-Item -ItemType Directory -Path $distDir -Force | Out-Null

Write-Host "Compiling Program.cs with .NET Framework 4.8 csc.exe..."
& $csc /nologo /target:winexe /platform:anycpu /optimize+ /codepage:65001 /utf8output `
    /out:$exeOut `
    /r:System.dll `
    /r:System.Core.dll `
    /r:System.Drawing.dll `
    /r:System.Windows.Forms.dll `
    /r:System.Xml.dll `
    /r:Microsoft.CSharp.dll `
    $srcFile

if ($LASTEXITCODE -ne 0) {
    throw "Compilation failed with exit code $LASTEXITCODE"
}

Copy-Item $addonSrc $addonDst -Recurse -Force
Copy-Item (Join-Path $pocDir "USAGE.txt") (Join-Path $distDir "使用说明.txt") -Force

if (Test-Path $zipOut) { Remove-Item $zipOut -Force }
Compress-Archive -Path (Join-Path $distDir "*") -DestinationPath $zipOut -Force

$exeSize = (Get-Item $exeOut).Length
$zipSize = (Get-Item $zipOut).Length
Write-Host "Build succeeded!"
Write-Host "  EXE: $exeOut ($exeSize bytes)"
Write-Host "  ZIP: $zipOut ($zipSize bytes)"
