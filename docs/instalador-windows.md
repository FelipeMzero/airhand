# Instalador Windows do iRemote (Português - Brasil)

Este guia cobre a compilação e implantação do instalador do iRemote para **Windows x64 e x86** em Português (Brasil), apontando por padrão para o servidor de retransmissão **`10.172.2.181:4433`** (QUIC / UDP). A versão x64 inclui o motor P2P RustDesk embutido; a versão x86 é modo local/AD/LAN sem motor P2P embutido.

## Principais melhorias incluídas

- **Idioma Português (Brasil) completo**:
  - Telas do instalador e desinstalador NSIS em PT-BR (`PortugueseBR`).
  - Aplicativo desktop, menu da bandeja do sistema, descrição do Serviço do Windows e comentários do arquivo `config.toml` em Português (Brasil).
  - Idioma fixo: **Português (Brasil)**. A interface segue o idioma do sistema (somente pt-BR); outras tags automaticamente fazem fallback para pt.
- **Servidor pré-configurado**:
  - Compilado com padrão **`10.172.2.181:4433`** e impressão digital TLS SHA-256 fixada (`98882041809c7cb51de34902a81c2d67b039d122cec9163fe85c629bf0e617d2`) em `client/src-tauri/src/config.rs` e no script de build.
  - Pode ser alterado depois em **Configurações → Servidor** ou passado por parâmetro na instalação.
- **Regras automáticas no Firewall do Windows**:
  - Na instalação para **todos os usuários**, cria automaticamente regras UDP de entrada e saída no Windows Defender Firewall para o `airhand.exe` (removidas automaticamente na desinstalação).
- **Suporte completo a implantação silenciosa e personalizada**:
  - Parâmetros de linha de comando para configurar servidor, impressão digital SHA-256, inicialização automática, bloqueio de tela, terminal remoto, driver de monitor virtual (MttVDD) e driver `usbip-win2`.
- **Acesso não supervisionado centralizado no servidor + LDAP / Active Directory + busca por código, IP ou hostname**:
  - Defina `AIRHAND_UNATTENDED_PASSWORD` e/ou `AIRHAND_LDAP_*` no `airhand-server` (e opcionalmente no `airhand-web`).
  - Conecte diretamente por **código de 6 dígitos**, **IP local**, **hostname / FQDN** ou **nome completo do usuário no Active Directory**, com seletor de estações para Windows Server RDS.
  - Para desabilitar o acesso não supervisionado em uma máquina específica, defina `unattended_access = false` no `config.toml` local.
- **Teclado automático ao passar o mouse na tela remota**:
  - Ao mover o mouse para dentro da tela remota, o teclado responde automaticamente na máquina controlada; ao sair, libera teclas pressionadas e devolve o teclado ao sistema local.
- **Suporte multi-estação para Windows Server (RDS / Terminal Services)**:
  - O serviço Windows (`Airhand`) supervisiona automaticamente um agente independente para a sessão de console e para **cada sessão RDS/RDP ativa** (`WTSEnumerateSessionsW`), sem colisão de mutex, named pipe ou `config.toml` (trava entre processos e códigos dedicados por estação em `[session_codes]`).
  - Fallback automático de captura de tela via **GDI (`BitBlt`)** quando o DXGI Desktop Duplication não está disponível em sessões RDP do Windows Server.
  - Metadados ao vivo (IPs locais, nome da estação como `Console` ou `RDP-Tcp#1`, ID da sessão e usuário `DOMINIO\usuario`) enviados automaticamente ao diretório do servidor.

---

## Como compilar o instalador no Windows

### Pré-requisitos

1. **Node.js 20+**: `winget install OpenJS.NodeJS.LTS`
2. **Rust (toolchain MSVC)**: `winget install Rustlang.Rustup` e instale os targets:
   ```powershell
   rustup toolchain install stable-x86_64-pc-windows-msvc
   rustup target add i686-pc-windows-msvc   # para build x86 (32 bits)
   ```
3. **CMake**: `winget install Kitware.CMake`
4. **Visual Studio 2022 Build Tools (C++)**:
   ```powershell
   winget install Microsoft.VisualStudio.2022.BuildTools --override "--quiet --wait --add Microsoft.VisualStudio.Workload.VCTools --includeRecommended"
   ```
5. *(Opcional)* **NASM** para otimização assembly do OpenH264.

### Compilando

Na pasta raiz do repositório (`airhand`), execute:

```powershell
# Ambos x64 e x86 (padrão)
.\build-windows.ps1

# Apenas x64
.\build-windows.ps1 -Architectures x64

# Apenas x86
.\build-windows.ps1 -Architectures x86

# Com impressão digital do servidor e arquitetura específica
.\build-windows.ps1 -Server "10.172.2.181:4433" -Fingerprint "<64-digitos-hex>" -Architectures x64,x86
```

Para fixar também a impressão digital SHA-256 do certificado do servidor `10.172.2.181`:

```powershell
.\build-windows.ps1 -Server "10.172.2.181:4433" -Fingerprint "<64-digitos-hex-do-log-do-servidor>"
```

O instalador final será gerado em:

```text
client\src-tauri\target\release\bundle\nsis\iRemote_<versão>_x64-setup.exe
client\src-tauri\target\release\bundle\nsis\iRemote_<versão>_x86-setup.exe
client\src-tauri\target\release\bundle\msi\iRemote_<versão>_x64_pt-BR.msi
client\src-tauri\target\release\bundle\msi\iRemote_<versão>_x86_pt-BR.msi
```

---

## Parâmetros de linha de comando do instalador

| Parâmetro | Descrição |
|---|---|
| `/AllUsers` | Instala para todos os usuários como Serviço do Windows (recomendado; requer administrador). |
| `/CurrentUser` | Instala apenas para o usuário atual (sem serviço do sistema). |
| `/S` | Instalação silenciosa (sem janelas). |
| `/SERVER=host:porta` | Sobrescreve o servidor padrão (`10.172.2.181:4433`). |
| `/SERVER_FP=<sha256>` | Define a impressão digital SHA-256 fixa do certificado do servidor. |
| `/LANG=pt\|en\|zh` | Define o idioma inicial do aplicativo (padrão na instalação nova: `pt`). |
| `/AUTOSTART` / `/NOAUTOSTART` | Ativa ou desativa a inicialização automática com o Windows. |
| `/NOLOCKONEND` | Desativa o bloqueio automático de tela ao encerrar o controle remoto. |
| `/NOTERMINAL` | Desativa o terminal remoto neste computador. |
| `/VDD` / `/NOVDD` | Instala ou ignora o driver de monitor virtual (MttVDD) sem perguntar. |
| `/USBIP` / `/NOUSBIP` | Instala ou ignora o driver `usbip-win2` (controles e microfone) sem perguntar. |
| `/NOFIREWALL` | Não cria regras automáticas no Firewall do Windows. |

### Exemplos de implantação

Instalação silenciosa padrão corporativa (todos os usuários, servidor `10.172.2.181:4433`, firewall automático, com monitor virtual e sem `usbip-win2`):

```powershell
.\iRemote_0.4.13_x64-setup.exe /S /AllUsers /VDD /NOUSBIP
```

Instalação silenciosa apontando para outro endereço ou fixando certificado:

```powershell
.\iRemote_0.4.13_x64-setup.exe /S /AllUsers /SERVER=10.172.2.181:4433 /SERVER_FP=<sha256> /NOVDD /NOUSBIP
```
