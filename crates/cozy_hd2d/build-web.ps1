$ErrorActionPreference = "Stop"
$crateDir = Split-Path -Parent $MyInvocation.MyCommand.Path
Push-Location $crateDir
try {
    Write-Host "[1/2] Compilando fazendinha_cozy_hd2d para wasm32-unknown-unknown (Release)..." -ForegroundColor Cyan
    cargo build --release --target wasm32-unknown-unknown

    $wasmIn = Join-Path $crateDir "target\wasm32-unknown-unknown\release\fazendinha_cozy_hd2d.wasm"
    $pkgOut = Join-Path $crateDir "web\pkg"
    New-Item -ItemType Directory -Force -Path $pkgOut | Out-Null

    Write-Host "[2/2] Gerando bindings WebAssembly/WebGPU em crates/cozy_hd2d/web/pkg..." -ForegroundColor Cyan
    wasm-bindgen --target web --out-name cozy_hd2d --out-dir $pkgOut --no-typescript $wasmIn

    Write-Host "Build WebGPU concluído com sucesso em: $crateDir\web" -ForegroundColor Green
} finally {
    Pop-Location
}
