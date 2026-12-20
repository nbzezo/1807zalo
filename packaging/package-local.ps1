# Build and package 1807zalo locally on Windows (Portable .exe + Inno Setup .exe)
# without mutating tracked packaging templates (which keep the 0.0.0 sentinel).
$ErrorActionPreference = "Stop"

$RootDir = Split-Path -Parent $PSScriptRoot
Push-Location $RootDir
try {
    $MetaJson = cargo metadata --locked --no-deps --format-version 1 | ConvertFrom-Json
    $Pkg = $MetaJson.packages | Where-Object { $_.name -eq "zalo1807" } | Select-Object -First 1
    $Ver = $Pkg.version
    if (-not $Ver) {
        throw "Could not resolve 1807zalo version from Cargo.toml"
    }
    # Honour CARGO_TARGET_DIR / build.target-dir (a target dir shared across worktrees).
    $TargetDir = $MetaJson.target_directory
    if (-not $TargetDir) {
        throw "Could not resolve the cargo target directory from cargo metadata"
    }
    $BuiltExe = Join-Path $TargetDir "release\1807zalo.exe"

    Write-Host "=== Building 1807zalo v$Ver ==="
    cargo build --release --locked --bin 1807zalo

    New-Item -ItemType Directory -Force -Path dist | Out-Null
    $PortableOut = "dist\1807zalo-$Ver-portable-windows-x86_64.exe"
    Copy-Item $BuiltExe $PortableOut -Force
    Write-Host "=== Built $PortableOut ==="

    if (Get-Command iscc -ErrorAction SilentlyContinue) {
        iscc "/DMyAppVersion=$Ver" "/DMyAppTargetDir=$TargetDir" "packaging\windows\installer.iss"
        $SetupOut = "dist\1807zalo-$Ver-setup-windows-x86_64.exe"
        Move-Item "dist\1807zalo-setup-windows-x86_64.exe" $SetupOut -Force
        Write-Host "=== Built $SetupOut ==="
    } else {
        Write-Warning "Inno Setup (iscc) not found in PATH; skipped setup installer generation."
    }
} finally {
    Pop-Location
}
