<#
.SYNOPSIS
    Compila os instaladores Windows (NSIS e MSI) do iRemote em Português (Brasil).

.DESCRIPTION
    Verifica os pré-requisitos de build no Windows, executa os testes do frontend
    e gera os instaladores NSIS/MSI pré-configurados para o servidor informado
    (padrão: 10.172.2.181:4433).

.EXAMPLE
    .\build-windows.ps1

.EXAMPLE
    .\build-windows.ps1 -Server "10.172.2.181:4433" -Fingerprint "<sha256-64-hex>"
#>
[CmdletBinding()]
param(
    [string]$Server = "10.172.2.181:4433",
    [string]$Fingerprint = "98882041809c7cb51de34902a81c2d67b039d122cec9163fe85c629bf0e617d2",
    [string]$UpdateRepo = "",
    [string]$Bundles = "msi,nsis",
    [switch]$SkipTests,
    [switch]$SkipNpmInstall
)

$ErrorActionPreference = "Stop"

function Write-Step([string]$Message) {
    Write-Host ""
    Write-Host "==> $Message" -ForegroundColor Cyan
}

function Write-Warn([string]$Message) {
    Write-Host "[AVISO] $Message" -ForegroundColor Yellow
}

function Write-Fail([string]$Message) {
    Write-Host "[ERRO] $Message" -ForegroundColor Red
}

function Find-Executable([string]$Name, [string[]]$ExtraPaths = @()) {
    $cmd = Get-Command $Name -ErrorAction SilentlyContinue
    if ($cmd) { return $cmd.Source }
    foreach ($p in $ExtraPaths) {
        if (Test-Path $p) { return $p }
    }
    return $null
}

$RepoRoot = Split-Path -Parent $MyInvocation.MyCommand.Path
$ClientDir = Join-Path $RepoRoot "client"

Write-Host "============================================================" -ForegroundColor Green
Write-Host " iRemote — Compilação dos Instaladores Windows (PT-BR)" -ForegroundColor Green
Write-Host " Servidor padrão: $Server" -ForegroundColor Green
if ($Fingerprint) {
    Write-Host " Impressão digital: $Fingerprint" -ForegroundColor Green
} else {
    Write-Host " Impressão digital: (vazia — confiar na primeira conexão)" -ForegroundColor DarkGray
}
Write-Host "============================================================" -ForegroundColor Green

Write-Step "Verificando pré-requisitos de build no Windows"

$missing = @()

$nodeExe = Find-Executable "node"
if (-not $nodeExe) {
    $missing += "Node.js 20+ (winget install OpenJS.NodeJS.LTS)"
} else {
    Write-Host "  Node.js: $(& $nodeExe --version)"
}

$npmExe = Find-Executable "npm"
if (-not $npmExe) {
    $missing += "npm (incluído no Node.js)"
}

$rustcExe = Find-Executable "rustc"
$cargoExe = Find-Executable "cargo"
if (-not $rustcExe -or -not $cargoExe) {
    $missing += "Rust toolchain MSVC (winget install Rustlang.Rustup)"
} else {
    Write-Host "  Rust: $(& $rustcExe --version)"
}

$cmakeExe = Find-Executable "cmake" @(
    "C:\Program Files\CMake\bin\cmake.exe",
    "C:\Program Files (x86)\CMake\bin\cmake.exe",
    "C:\Program Files (x86)\Microsoft Visual Studio\2022\BuildTools\Common7\IDE\CommonExtensions\Microsoft\CMake\CMake\bin\cmake.exe",
    "C:\Program Files\Microsoft Visual Studio\2022\Community\Common7\IDE\CommonExtensions\Microsoft\CMake\CMake\bin\cmake.exe",
    "C:\Program Files\Microsoft Visual Studio\2022\Professional\Common7\IDE\CommonExtensions\Microsoft\CMake\CMake\bin\cmake.exe",
    "C:\Program Files\Microsoft Visual Studio\2022\Enterprise\Common7\IDE\CommonExtensions\Microsoft\CMake\CMake\bin\cmake.exe"
)
if (-not $cmakeExe) {
    $missing += "CMake (winget install Kitware.CMake)"
} else {
    $cmakeDir = Split-Path -Parent $cmakeExe
    if ($env:Path -notlike "*$cmakeDir*") {
        $env:Path = "$cmakeDir;$env:Path"
    }
    if ($cmakeExe -like "*Visual Studio\2022*" -and -not $env:CMAKE_GENERATOR) {
        $env:CMAKE_GENERATOR = "Visual Studio 17 2022"
    }
    Write-Host "  CMake: $(& $cmakeExe --version | Select-Object -First 1)"
}

# Verifica Visual Studio Build Tools / linker MSVC
$hasMsvc = $false
if (Get-Command "cl.exe" -ErrorAction SilentlyContinue) {
    $hasMsvc = $true
} else {
    $vswhere = "${env:ProgramFiles(x86)}\Microsoft Visual Studio\Installer\vswhere.exe"
    if (Test-Path $vswhere) {
        $vsPath = & $vswhere -latest -products * -requires Microsoft.VisualStudio.Component.VC.Tools.x86.x64 -property installationPath
        if ($vsPath) { $hasMsvc = $true }
    }
}
if (-not $hasMsvc) {
    $missing += "Visual Studio Build Tools C++ (winget install Microsoft.VisualStudio.2022.BuildTools --override `"--quiet --wait --add Microsoft.VisualStudio.Workload.VCTools --includeRecommended`")"
} else {
    Write-Host "  MSVC C++ Build Tools: encontrado"
}

# NASM é opcional (otimização de fallback OpenH264)
$nasmExe = Find-Executable "nasm" @("C:\Program Files\NASM\nasm.exe")
if (-not $nasmExe) {
    Write-Warn "NASM não encontrado (opcional — OpenH264 será compilado sem assembly x86)."
} else {
    $nasmDir = Split-Path -Parent $nasmExe
    if ($env:Path -notlike "*$nasmDir*") {
        $env:Path = "$nasmDir;$env:Path"
    }
    Write-Host "  NASM: encontrado"
}

if ($missing.Count -gt 0) {
    Write-Fail "Ferramentas obrigatórias ausentes para compilar o instalador Windows:"
    foreach ($item in $missing) {
        Write-Host "  - $item" -ForegroundColor Red
    }
    Write-Host ""
    Write-Host "Instale os itens acima, abra um novo terminal PowerShell e execute .\build-windows.ps1 novamente." -ForegroundColor Yellow
    exit 1
}

# Valida formato básico de servidor (host:porta)
if ($Server -notmatch '^.+:\d{1,5}$') {
    Write-Fail "Endereço de servidor inválido: '$Server'. Use o formato host:porta (ex.: 10.172.2.181:4433)."
    exit 1
}

# Valida impressão digital SHA-256 se informada
if ($Fingerprint) {
    $cleanFp = ($Fingerprint -replace '[:\s]', '')
    if ($cleanFp -notmatch '^[0-9A-Fa-f]{64}$') {
        Write-Fail "Impressão digital inválida: deve conter exatamente 64 dígitos hexadecimais (':' e espaços são permitidos)."
        exit 1
    }
}

# Garante uso da toolchain MSVC no Windows (necessária para /DELAYLOAD:mfplat.dll e CRT estático)
$rustupExe = Find-Executable "rustup"
if ($rustupExe) {
    $toolchains = & $rustupExe toolchain list
    if ($toolchains -match 'stable-x86_64-pc-windows-msvc') {
        $env:RUSTUP_TOOLCHAIN = "stable-x86_64-pc-windows-msvc"
        Write-Host "  Toolchain Rust selecionada: stable-x86_64-pc-windows-msvc"
    } else {
        Write-Warn "Toolchain stable-x86_64-pc-windows-msvc não instalada. Instale com: rustup toolchain install stable-x86_64-pc-windows-msvc"
    }
}

Push-Location $ClientDir
try {
    if (-not $SkipNpmInstall -and -not (Test-Path (Join-Path $ClientDir "node_modules"))) {
        Write-Step "Instalando dependências do frontend (npm ci)"
        & npm ci --no-audit --no-fund
        if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
    }

    if (-not $SkipTests) {
        Write-Step "Executando verificação de tipos e testes do frontend"
        & npm test
        if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
    }

    Write-Step "Compilando os instaladores Windows ($Bundles) do iRemote (servidor: $Server)"
    $env:AIRHAND_SERVER = $Server
    $env:AIRHAND_SERVER_FP = $Fingerprint
    if ($UpdateRepo) {
        $env:AIRHAND_UPDATE_REPO = $UpdateRepo
    } else {
        Remove-Item Env:AIRHAND_UPDATE_REPO -ErrorAction SilentlyContinue
    }

    & npx tauri build --bundles $Bundles
    if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }

    $bundleRoot = Join-Path $ClientDir "src-tauri\target\release\bundle"
    $artifacts = @()
    $artifacts += Get-ChildItem -Path (Join-Path $bundleRoot "nsis") -Filter "*-setup.exe" -ErrorAction SilentlyContinue
    $artifacts += Get-ChildItem -Path (Join-Path $bundleRoot "msi") -Filter "*.msi" -ErrorAction SilentlyContinue

    if ($artifacts.Count -gt 0) {
        Write-Host ""
        Write-Host "============================================================" -ForegroundColor Green
        Write-Host " Instaladores Windows do iRemote gerados com sucesso!" -ForegroundColor Green
        foreach ($art in $artifacts) {
            $hash = (Get-FileHash -Algorithm SHA256 -Path $art.FullName).Hash.ToLowerInvariant()
            $sizeMb = [Math]::Round($art.Length / 1MB, 2)
            Write-Host " Arquivo : $($art.FullName) ($sizeMb MB)" -ForegroundColor Green
            Write-Host " SHA-256 : $hash" -ForegroundColor Green
        }
        Write-Host " Servidor: $Server" -ForegroundColor Green
        Write-Host "============================================================" -ForegroundColor Green
    } else {
        Write-Warn "Build finalizado, mas nenhum instalador foi encontrado em $bundleRoot."
    }
} finally {
    Pop-Location
}
