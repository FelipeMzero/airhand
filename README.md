# iRemote — Acesso Remoto Corporativo de Baixa Latência

O **iRemote** é uma solução de acesso remoto de alto desempenho baseada em **QUIC (UDP)** com criptografia ponta a ponta **Noise**, codificação por hardware (**AV1 / HEVC / H.264**), áudio, transferência de arquivos pela área de transferência, terminal remoto e suporte nativo a ambientes corporativos **Windows & Windows Server (RDS / Terminal Services)** com integração **LDAP / Active Directory**.

---

## Principais Recursos

- **Conexão por Código, IP Local ou Hostname**:
  - Conecte digitando o **código de 6 dígitos**, o **IP local** (`10.172.5.36`), o **hostname / FQDN** (`SRV-TS01` / `srv-ts01.empresa.local`) ou o **nome completo do usuário no Active Directory**.
  - Quando o alvo é um **Windows Server com múltiplas estações RDS**, o iRemote exibe um seletor instantâneo com cada sessão ativa (`Console`, `RDP-Tcp#1 · DOMINIO\usuario`, etc.).
- **Acesso Não Supervisionado Centralizado + Escolha de Autorização**:
  - Defina a senha global no servidor (`AIRHAND_UNATTENDED_PASSWORD`) ou use credenciais do **Active Directory (`usuario:senha`)** para conectar sem precisar do código de pareamento exibido na máquina cliente.
  - Opção **"Lembrar senha para sempre acessar"** ou alternância imediata para o **código de pareamento de 6 dígitos** fornecido pelo usuário remoto.
- **Integração LDAP / Active Directory (Pure-Rust LDAPv3 / LDAPS)**:
  - Autenticação administrativa de técnicos via **Active Directory** (com restrição opcional a um grupo do AD, ex.: `TI-Admins` ou `Domain Admins`), tanto no servidor relay quanto no **Console Web**.
  - Sincronização em cache de **computadores e usuários do AD** (`displayName`, `department`, `OU`, `dNSHostName`, `description`) para busca instantânea por **nome real da pessoa, setor ou descrição do equipamento**.
- **Suporte Multi-Estação para Windows Server (RDS / Terminal Services)**:
  - O Serviço do Windows (`iRemote`) supervisiona um agente independente para a sessão de **Console** e para **cada sessão RDP/RDS ativa** (`WTSEnumerateSessionsW`), com mutex e named pipe por sessão, trava entre processos para `config.toml` e códigos persistentes individuais em `[session_codes]`.
  - **Fallback automático de captura GDI (`BitBlt`)** quando o DXGI Desktop Duplication não está disponível em sessões RDP do Windows Server.
- **Teclado Automático na Área Remota (Hover Focus)**:
  - Ao mover o mouse para dentro da tela remota, o teclado responde automaticamente dentro da máquina controlada (incluindo `Keyboard Lock` para `Win` / `Alt+Tab` em tela cheia).
  - Ao sair com o mouse da área remota, o iRemote libera teclas pressionadas e devolve imediatamente o teclado para o sistema local.
- **Produtividade, Filtros, Favoritos e Auditoria**:
  - Filtros rápidos no diretório (**Todos**, **Windows Server / RDS**, **Em uso**), botão de **Copiar IP** em 1 clique e **Favoritos (★)** fixados no topo de *Meus dispositivos*.
  - Log estruturado de auditoria em **JSONL** (`AIRHAND_AUDIT_LOG=/data/audit.jsonl`) registrando acessos não supervisionados, buscas no diretório, ator (AD ou senha global), IP e falhas.
- **Instalador Windows PT-BR (NSIS e MSI)**:
  - Totalmente em **Português (Brasil)**, pré-configurado para `10.172.2.181:4433` com impressão digital TLS SHA-256 fixada e regras automáticas no Windows Defender Firewall.

---

## Downloads (Windows x64 — PT-BR)

Baixe os instaladores compilados automaticamente na aba [Releases (`windows-msi-ptbr`)](https://github.com/FelipeMzero/airhand/releases/tag/windows-msi-ptbr):

- **Instalador completo (NSIS `.exe`):** `iRemote_0.4.2_x64-setup.exe`
- **Instalador corporativo / GPO (MSI `.msi`):** `iRemote_0.4.2_x64_pt-BR.msi`

Consulte [docs/instalador-windows.md](docs/instalador-windows.md) para parâmetros de implantação silenciosa (`/S /AllUsers /SERVER=... /VDD /NOUSBIP`).

---

## Configuração do Servidor Docker + LDAP / Active Directory

### 1. Servidor Relay (`docker-compose.yml` + `.env`)

No diretório do servidor (ex.: `/opt/airhand`), configure o arquivo `.env`:

```env
AIRHAND_VERSION=0.4.2

# Senha global de acesso não supervisionado e busca de estações
AIRHAND_UNATTENDED_PASSWORD=SuaSenhaForteAqui

# ── Integração LDAP / Active Directory (Windows Server) ──
# Use ldap://IP_DO_AD:389 ou ldaps://dc01.empresa.local:636
AIRHAND_LDAP_URL=ldap://10.172.2.10:389
AIRHAND_LDAP_BASE_DN=DC=empresa,DC=local
# Conta administrativa ou de serviço do Windows Server para busca por nome/setor/FQDN
AIRHAND_LDAP_BIND_DN=EMCNET\Administrator
AIRHAND_LDAP_BIND_PASSWORD=SenhaDoAdministradorAD
# Domínio padrão (NetBIOS ou DNS) para completar logins curtos
AIRHAND_LDAP_DOMAIN=EMCNET
# Grupo do AD autorizado a acessar/pesquisar (opcional; vazio = qualquer usuário válido do AD)
AIRHAND_LDAP_ALLOWED_GROUP=TI-Admins
# Defina true para aceitar certificados LDAPS autoassinados internos
AIRHAND_LDAP_INSECURE_TLS=false

# Log de auditoria em JSONL
AIRHAND_AUDIT_LOG=/data/audit.jsonl
```

> **Resolução de hostnames (DNS interno no Docker):**
> Caso aponte `AIRHAND_LDAP_URL` para um hostname (ex.: `ldaps://dc01.empresa.local:636`), adicione o DNS do seu Active Directory no `docker-compose.override.yml`:
> ```yaml
> services:
>   airhand:
>     dns:
>       - 10.172.2.10
> ```

Suba ou atualize o servidor preservando os certificados em `./data/`:

```bash
docker compose up -d
docker compose logs -f airhand-server
```

### 2. Console Web (`web/docker-compose.yml` + `web/.env`)

No diretório `web/` (ex.: `/opt/airhand/web`), configure `web/.env`:

```env
AIRHAND_SERVER=10.172.2.181:4433
AIRHAND_SERVER_FP=<sha256-do-log-do-servidor>
AIRHAND_NAME=iRemote Web
AIRHAND_WEB_PORT=80
# Senha local de contingência (opcional se usar LDAP)
AIRHAND_WEB_PASSWORD=SuaSenhaWeb
# Pré-autoriza busca e acesso não supervisionado no console web
AIRHAND_UNATTENDED_PASSWORD=SuaSenhaForteAqui
AIRHAND_WEB_CERT_NAMES=localhost,10.172.2.181

# Opcional: login no Console Web com usuário e senha do Active Directory
AIRHAND_LDAP_URL=ldap://10.172.2.10:389
AIRHAND_LDAP_BASE_DN=DC=empresa,DC=local
AIRHAND_LDAP_DOMAIN=EMCNET
AIRHAND_LDAP_ALLOWED_GROUP=TI-Admins
AIRHAND_LDAP_INSECURE_TLS=false
```

Suba o console web:

```bash
cd web && docker compose up -d
```

Acesse via navegador em `https://10.172.2.181`.

---

## Acesso Externo (Fora da Rede Local)

Como o relay usa **QUIC sobre UDP porta `4433`** e o console web usa **HTTPS TCP `443`**:

1. **IP Público + DDNS + Port Forward (clientes externos sem VPN):**
   - Encaminhe **`UDP 4433` → `10.172.2.181:4433`** (obrigatório para o relay) e opcionalmente **`TCP 443` → `10.172.2.181:443`** (console web).
   - Inclua seu domínio externo em `AIRHAND_CERT_NAMES` (ex.: `airhand,localhost,10.172.2.181,remoto.suaempresa.com.br`).
2. **VPN Mesh (Tailscale / ZeroTier / WireGuard):**
   - Instale no servidor Docker e nos equipamentos externos para trafegar `UDP 4433` e `HTTPS 443` criptografados sem abrir portas no roteador.
3. **VPS externa (para redes em CGNAT):**
   - Execute o container `airhand-server` em uma VPS com porta `UDP 4433` aberta.

---

## Estrutura do Projeto

| Caminho | Descrição |
|---|---|
| `crates/airhand-proto` | Protocolo CBOR v10 (sinalização, diretório de estações, mídia, terminal, arquivos) |
| `crates/airhand-ldap` | Cliente LDAPv3 / LDAPS puro em Rust (Bind AD, validação de grupo, sincronização de computadores e usuários) |
| `crates/airhand-link` | Camada de transporte QUIC, criptografia ponta a ponta Noise, console WebSocket |
| `server/` | Servidor relay QUIC, controle de acesso, busca enriquecida AD e auditoria JSONL |
| `web/` | Console Web HTTPS/WSS com login local e Active Directory |
| `client/` | Aplicativo Desktop Tauri v2 + React (Windows Service multi-estação RDS, captura DXGI + GDI, teclado hover) |
| `docs/instalador-windows.md` | Guia detalhado de compilação e implantação silenciosa no Windows |

---

## Testes

```bash
# Protocolo, LDAP (com mock AD TCP), Link e Servidor Relay
cargo test --workspace

# Console Web
cargo test --manifest-path web/Cargo.toml

# Frontend (TypeScript, i18n pt/en/zh, input hover, console e build)
cd client && npm test && npm run build
```

## Licença

MIT
