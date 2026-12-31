param(
    [string]$Version = "0.1.0",
    [string]$OutDir = "dist",
    [switch]$SkipBuild
)

$ErrorActionPreference = "Stop"

$RepoRoot = (Resolve-Path (Join-Path $PSScriptRoot "..")).Path
$BinName = "files-gpui.exe"
$StageName = "files-rs-$Version-windows-x86_64"
$StageDir = Join-Path $RepoRoot (Join-Path $OutDir $StageName)
$ZipPath = Join-Path $RepoRoot (Join-Path $OutDir "$StageName.zip")

if (-not $SkipBuild) {
    Write-Host "Building release binary..."
    Push-Location $RepoRoot
    try {
        cargo build --release --bin files-gpui
        if ($LASTEXITCODE -ne 0) {
            throw "cargo build failed with exit code $LASTEXITCODE"
        }
    } finally {
        Pop-Location
    }
}

$BinaryPath = Join-Path $RepoRoot "target\release\$BinName"
if (-not (Test-Path $BinaryPath)) {
    throw "Release binary not found at $BinaryPath"
}

Write-Host "Staging Windows package at $StageDir..."
if (Test-Path $StageDir) { Remove-Item -Recurse -Force $StageDir }
if (Test-Path $ZipPath) { Remove-Item -Force $ZipPath }
New-Item -ItemType Directory -Force -Path $StageDir | Out-Null

Copy-Item $BinaryPath (Join-Path $StageDir $BinName)
Copy-Item (Join-Path $RepoRoot "README.md") (Join-Path $StageDir "README.md")

$LocalesDir = Join-Path $RepoRoot "locales"
if (Test-Path $LocalesDir) {
    Copy-Item -Recurse $LocalesDir (Join-Path $StageDir "locales")
}

$PdfiumDll = Join-Path $RepoRoot "thirdparty\pdfium\pdfium.dll"
if (Test-Path $PdfiumDll) {
    Copy-Item $PdfiumDll (Join-Path $StageDir "pdfium.dll")
}

Write-Host "Creating archive $ZipPath..."
Compress-Archive -Path "$StageDir\*" -DestinationPath $ZipPath -Force
Write-Host "Done: $ZipPath"
