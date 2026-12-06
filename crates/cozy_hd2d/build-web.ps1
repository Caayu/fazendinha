<#
.SYNOPSIS
    Compila o app HD-2D (Bevy + WebGPU) para o navegador e gera o pacote em web\pkg.

.DESCRIPTION
    Duas etapas:

    1. `cargo build --release --target wasm32-unknown-unknown` compila o crate
       fazendinha_cozy_hd2d para WebAssembly "puro" (sem sistema operacional nem WASI). O
       resultado é um .wasm cujas importações e exportações ainda são as de baixo nível
       geradas pelo `#[wasm_bindgen]`.
    2. `wasm-bindgen` lê esse .wasm e gera, em web\pkg, o par cozy_hd2d.js (a "cola" JS que
       converte strings, objetos e callbacks entre JS e Rust e expõe as funções
       `#[wasm_bindgen]`) + cozy_hd2d_bg.wasm (o binário ajustado). `--target web` produz
       um módulo ES carregável direto por `import` no navegador, sem bundler; é o que
       web\index.html importa. `--no-typescript` dispensa os arquivos .d.ts.

    A versão da ferramenta `wasm-bindgen` (wasm-bindgen-cli) precisa ser a mesma da
    dependência `wasm-bindgen` no Cargo.lock, senão a geração falha.

    Depois, sirva a pasta com `node crates/cozy_hd2d/serve-web.mjs` e abra
    http://127.0.0.1:8090/ num navegador com WebGPU.

.EXAMPLE
    powershell -ExecutionPolicy Bypass -File crates\cozy_hd2d\build-web.ps1
#>

# Qualquer erro de cmdlet interrompe o script. Atenção: isso não cobre programas externos
# (cargo, wasm-bindgen): no Windows PowerShell 5.1 um código de saída diferente de zero não
# lança exceção. Por isso cada chamada externa é seguida de `Assert-ExitCode`, que confere
# `$LASTEXITCODE` e para o script — sem isso, um cargo que falhou deixaria o wasm-bindgen
# empacotar o binário antigo e o build "passaria" (AUD-06).
$ErrorActionPreference = "Stop"

# Para o script se o último programa externo terminou com erro. `$step` só nomeia a etapa na
# mensagem. Lançar (`throw`) em vez de `exit` deixa o `finally` abaixo restaurar a pasta.
function Assert-ExitCode([string]$step) {
    if ($LASTEXITCODE -ne 0) { throw "$step falhou (código de saída $LASTEXITCODE)." }
}
# Pasta do crate (onde este script está), independentemente de onde ele foi chamado.
$crateDir = Split-Path -Parent $MyInvocation.MyCommand.Path
# Entra na pasta do crate durante a compilação; o `finally` sempre volta à pasta original.
Push-Location $crateDir
try {
    Write-Host "[1/2] Compilando fazendinha_cozy_hd2d para wasm32-unknown-unknown (Release)..." -ForegroundColor Cyan
    cargo build --release --target wasm32-unknown-unknown
    Assert-ExitCode "cargo build"

    # Binário gerado pelo cargo (pasta target do próprio crate) e pasta de saída do pacote web.
    $wasmIn = Join-Path $crateDir "target\wasm32-unknown-unknown\release\fazendinha_cozy_hd2d.wasm"
    $pkgOut = Join-Path $crateDir "web\pkg"
    # -Force: cria a pasta se faltar e não reclama se já existir.
    New-Item -ItemType Directory -Force -Path $pkgOut | Out-Null

    Write-Host "[2/2] Gerando bindings WebAssembly/WebGPU em crates/cozy_hd2d/web/pkg..." -ForegroundColor Cyan
    wasm-bindgen --target web --out-name cozy_hd2d --out-dir $pkgOut --no-typescript $wasmIn
    Assert-ExitCode "wasm-bindgen"

    Write-Host "Build WebGPU concluído com sucesso em: $crateDir\web" -ForegroundColor Green
} finally {
    Pop-Location
}
