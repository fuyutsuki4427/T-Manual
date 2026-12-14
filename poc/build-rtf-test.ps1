$ErrorActionPreference = "Stop"
$OutputEncoding = [Console]::OutputEncoding = [Text.UTF8Encoding]::new($false)

$pocDir = Split-Path -Parent $MyInvocation.MyCommand.Path
$srcFile = Join-Path $pocDir "src\RtfClipboardTester.cs"
$distDir = Join-Path $pocDir "dist-rtf"
$exeOut = Join-Path $distDir "TManual-RTF-Test.exe"
$testExe = Join-Path $pocDir "selftest_tmp.exe"
$zipOut = Join-Path $pocDir "TManual-RTF-Test-win10.zip"

$csc = "C:\Windows\Microsoft.NET\Framework64\v4.0.30319\csc.exe"
if (-not (Test-Path $csc)) { throw "csc.exe not found at $csc" }

if (Test-Path $distDir) { Remove-Item $distDir -Recurse -Force }
New-Item -ItemType Directory -Path $distDir -Force | Out-Null

# 1. Compile console test binary and run --selftest
& $csc /nologo /target:exe /platform:anycpu /optimize+ /codepage:65001 /utf8output `
    /out:$testExe /r:System.dll /r:System.Core.dll /r:System.Drawing.dll /r:System.Windows.Forms.dll $srcFile
if ($LASTEXITCODE -ne 0) { throw "Test compile failed" }

Write-Host "Running RTF engine self-test..."
& $testExe --selftest
$testCode = $LASTEXITCODE
Remove-Item $testExe -Force -ErrorAction SilentlyContinue
if ($testCode -ne 0) { throw "RTF engine self-test FAILED (exit=$testCode)" }

# 2. Compile GUI winexe for distribution
& $csc /nologo /target:winexe /platform:anycpu /optimize+ /codepage:65001 /utf8output `
    /out:$exeOut /r:System.dll /r:System.Core.dll /r:System.Drawing.dll /r:System.Windows.Forms.dll $srcFile
if ($LASTEXITCODE -ne 0) { throw "GUI compile failed" }

$usage = @"
T-Manual 剪贴板 RTF 格式保真 & 底层改字验证工具 (v0.2)
==========================================================
1. 用 WPS 打开测试说明书，选中一段包含【复杂表格 + 组合标注图片】的内容，按 Ctrl+C。
2. 双击运行 TManual-RTF-Test.exe，点击 [1. 读取剪贴板]。
3. 点击 [2. 清空 -> 仅写回纯 RTF]，切回 WPS 空白处按 Ctrl+V，看表格和组合图片是否 100% 完好。
4. 在「要替换的原文字」里填入片段里的某个词（正文/表格/组合图标注里的词都可试），
   点击 [3. RTF 底层替换并写回剪贴板]，再回 WPS 按 Ctrl+V 看字变了、排版和组合图有没有乱！
5. 如果纯 RTF 少了组合图某些元素，再分别点 [对照 A: 仅写回 HTML] 和 [对照 B: 还原全格式快照] 回 WPS 粘贴对比。
6. 最后点 [复制诊断日志] 发给我，告诉我第 3、4 步肉眼看到的效果即可！
"@
[IO.File]::WriteAllText((Join-Path $distDir "使用说明.txt"), $usage, [Text.UTF8Encoding]::new($false))

if (Test-Path $zipOut) { Remove-Item $zipOut -Force }
Compress-Archive -Path (Join-Path $distDir "*") -DestinationPath $zipOut -Force

Write-Host "Package ready:"
Write-Host "  EXE: $exeOut ($((Get-Item $exeOut).Length) bytes)"
Write-Host "  ZIP: $zipOut ($((Get-Item $zipOut).Length) bytes)"
