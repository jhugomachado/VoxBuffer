#Requires -Version 5.1
<#
.SYNOPSIS
    Script de build e empacotamento nativo do VoxBuffer para Windows 10/11 (x64).
.DESCRIPTION
    Instala dependências Node, executa os testes do núcleo Rust e frontend, e gera
    o instalador NSIS (.exe) e MSI nativos via Tauri v2 + WebView2.
#>

$ErrorActionPreference = "Stop"

Write-Host "=== VoxBuffer Windows Build ===" -ForegroundColor Cyan

# Verificar pré-requisitos
$tools = @("node", "npm", "cargo", "rustc")
foreach ($t in $tools) {
    if (-not (Get-Command $t -ErrorAction SilentlyContinue)) {
        Write-Error "Ferramenta obrigatória não encontrada no PATH: $t"
        exit 1
    }
}

Write-Host "[1/4] Instalando dependências frontend (npm ci / install)..." -ForegroundColor Yellow
if (Test-Path "package-lock.json") {
    npm ci
} else {
    npm install
}

Write-Host "[2/4] Executando testes do núcleo Rust (voxbuffer-core)..." -ForegroundColor Yellow
cargo test --workspace

Write-Host "[3/4] Verificando tipos e testes do frontend..." -ForegroundColor Yellow
npm run test
npm run build

Write-Host "[4/4] Compilando e empacotando instalador Windows (NSIS/MSI)..." -ForegroundColor Yellow
npx tauri build

Write-Host ""
Write-Host "Build concluído! Instaladores gerados em:" -ForegroundColor Green
Write-Host "  src-tauri\target\release\bundle\nsis\"
Write-Host "  src-tauri\target\release\bundle\msi\"
