# iRemote Externo — Branding & Build Script para https://github.com/rustdesk/rustdesk.git
# Aplica a identidade institucional HRMJ / Instituto Mais Saúde e garante modo SEM servidor próprio
# (rede pública / P2P do RustDesk) antes da compilação a partir do código-fonte.
param(
    [Parameter(Mandatory = $true)]
    [string]$RustDeskDir,
    [Parameter(Mandatory = $true)]
    [string]$Version,
    [string]$RepoRoot = (Resolve-Path (Join-Path $PSScriptRoot "..\..")).Path
)

$ErrorActionPreference = "Stop"

Write-Host "Applying iRemote Externo (HRMJ / ISMS) branding to $RustDeskDir (v$Version)..."

# Garante que nenhuma variável de servidor privado seja embutida (modo externo sem servidor próprio).
Remove-Item Env:RENDEZVOUS_SERVER -ErrorAction SilentlyContinue
Remove-Item Env:RS_PUB_KEY -ErrorAction SilentlyContinue
Remove-Item Env:API_SERVER -ErrorAction SilentlyContinue

# Atualiza nome e descrição no Cargo.toml principal do RustDesk quando disponível.
$cargoToml = Join-Path $RustDeskDir "Cargo.toml"
if (Test-Path $cargoToml) {
    $content = Get-Content $cargoToml -Raw -Encoding UTF8
    $content = $content -replace '(?m)^description\s*=\s*".*"', 'description = "iRemote Externo (HRMJ / ISMS) - Acesso Remoto Externo via RustDesk"'
    Set-Content -Path $cargoToml -Value $content -Encoding UTF8
}

# Copia logos institucionais HRMJ e ISMS para os assets do projeto.
$assetsDir = Join-Path $RustDeskDir "flutter\assets\images"
if (Test-Path $assetsDir) {
    Copy-Item (Join-Path $RepoRoot "logo\hrmj.png") (Join-Path $assetsDir "hrmj.png") -Force -ErrorAction SilentlyContinue
    Copy-Item (Join-Path $RepoRoot "logo\isms.png") (Join-Path $assetsDir "isms.png") -Force -ErrorAction SilentlyContinue
}

# Define ícone do aplicativo usando o ícone do iRemote quando disponível.
$iremoteIco = Join-Path $RepoRoot "client\src-tauri\icons\icon.ico"
$rdIco = Join-Path $RustDeskDir "res\icon.ico"
if ((Test-Path $iremoteIco) -and (Test-Path (Split-Path $rdIco -Parent))) {
    Copy-Item $iremoteIco $rdIco -Force
}

Write-Host "Branding applied successfully (public P2P mode, no private server required)."
