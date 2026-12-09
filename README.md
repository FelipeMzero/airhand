# iRemote — Acesso Remoto Corporativo de Baixa Latência

O **iRemote** é uma solução de acesso remoto de alto desempenho baseada em **QUIC (UDP)** com criptografia ponta a ponta **Noise**, codificação por hardware (**AV1 / HEVC / H.264**), áudio, sincronização de área de transferência (texto, imagens/capturas de tela e arquivos), terminal remoto e suporte nativo a ambientes corporativos **Windows & Windows Server (RDS / Terminal Services)** com integração **LDAP / Active Directory**.

---

## Principais Recursos

- **Acesso Interno e Externo no Mesmo Aplicativo**:
  - **Acesso Interno (Corporativo / AD / LAN)**: pré-configurado para o servidor interno `10.172.2.181:4433` + Active Directory + descoberta/conexão LAN local sem servidor (`UDP 4434 / 4435`) + identidade institucional **HRMJ / Instituto Mais Saúde**.
  - **Acesso Externo Automático**: usa o próprio servidor iRemote. Quando a LAN não está acessível (fora do hospital), o cliente alterna automaticamente para o endereço público de fallback via **playit.gg**, sem instalar um segundo programa nem configurar servidor adicional.
- **Três Modos de Autorização de Conexão**:
  - **Senha de Acesso Não Supervisionado**: senha global do servidor, credencial do Active Directory (`usuario:senha`) ou **senha local opcional** (para conexões LAN diretas sem servidor);
  - **Aceite Interativo pelo Usuário Remoto**: popup em destaque na tela da máquina alvo com **Aceitar uma vez**, **Aceitar e lembrar** ou **Recusar** (com contagem regressiva de 45s e código de segurança);
  - **Código de Pareamento de 6 Dígitos**: código exibido na tela do outro usuário.
- **Busca e Conexão Local por IP / Hostname (Sem Servidor) + Diretório AD**:
  - Conecte digitando o **código de 6 dígitos**, ou pesquise diretamente por **IP local** (`10.172.2.50`), **hostname / FQDN** (`SRV-TS01`), **OU/setor** ou **nome completo do usuário no Active Directory** — funcionando tanto via servidor/AD quanto diretamente na **LAN local** mesmo com o servidor offline.
  - Colar um IP ou hostname na aba de código alterna automaticamente para a busca por **IP / Hostname** (e vice-versa), com autocompletar de buscas recentes e botão **Limpar histórico** em **Configurações → Geral**.
  - Quando o alvo é um **Windows Server com múltiplas estações RDS**, o iRemote exibe um seletor instantâneo com cada sessão ativa (`Console`, `RDP-Tcp#1 · DOMINIO\usuario`, etc.).
- **OTA Update Automático (Fork `FelipeMzero/airhand`)**:
  - Cada release Windows publicado gera automaticamente uma nova versão *patch* (`v0.4.3`, `v0.4.4`, …) com descrição das novidades e `SHA256SUMS.txt`. Os clientes instalados detectam novas versões automaticamente, exibem o changelog dentro do app e atualizam com 1 clique.
- **Integração LDAP / Active Directory (Pure-Rust LDAPv3 / LDAPS)**:
  - Autenticação administrativa de técnicos via **Active Directory** com suporte a **grupos aninhados** (`LDAP_MATCHING_RULE_IN_CHAIN`), verificação TLS com CAs do sistema ou CA corporativa (`AIRHAND_LDAP_CA_CERT=/data/ad-ca.pem`) e proteção contra brute-force/lockout.
  - Sincronização em cache paginada (**RFC 2696**, sem limite de 1.000 objetos) de **computadores e usuários do AD** (`displayName`, `department`, `OU`, `dNSHostName`, `operatingSystem`, `title`, `description`) para busca instantânea.
- **Suporte Multi-Estação para Windows Server (RDS / Terminal Services)**:
  - O Serviço do Windows supervisiona um agente independente para a sessão de **Console** e para **cada sessão RDP/RDS ativa** (`WTSEnumerateSessionsW`), com desligamento paralelo (<5s), trava rigorosa de `config.toml`, proteção contra parada indevida ou alteração global por usuários RDS sem privilégio de administrador e códigos persistentes individuais em `[session_codes]`.
  - **Fallback automático de captura GDI (`BitBlt`)** com **suporte a forma real do cursor** (ponteiro, texto I-beam, mão, redimensionamento), captura de janelas em camadas (`CAPTUREBLT`) e detecção completa de mudanças na tela.
- **Teclado Automático na Área Remota (Hover Focus)**:
  - Ao mover o mouse para dentro da tela remota (incluindo margens laterais/letterbox), o teclado responde automaticamente dentro da máquina controlada (com `Keyboard Lock` para `Win` / `Alt+Tab` em tela cheia e atalho `Win+L` para bloqueio).
  - Ao sair com o mouse da área remota ou abrir diálogos/menus, o iRemote libera teclas pressionadas e devolve imediatamente o teclado para o sistema local.
- **Produtividade, Diretório Inteligente, Favoritos e Auditoria**:
  - Diretório de máquinas com **filtro instantâneo enquanto digita**, contadores ao vivo (**Todos**, **Windows Server / RDS**, **Em uso**, **Favoritos**), **atualização automática (15s)**, botão de **Copiar IP** em 1 clique e **Favoritos (★)** sempre visíveis e fixados no topo.
  - Console Web com **sessões aleatórias de 256 bits por usuário**, redirecionamento automático para HTTPS, limite de tentativas por IP e botão **Encerrar sessão (Logout)**.
  - Log estruturado de auditoria em **JSONL** (`AIRHAND_AUDIT_LOG=/data/audit.jsonl`) com escape completo RFC 8259, drenagem no shutdown e **rotação automática por tamanho** (`AIRHAND_AUDIT_MAX_MB=20`).
- **Instalador Windows PT-BR (NSIS e MSI)**:
  - Totalmente em **Português (Brasil)**, pré-configurado para `10.172.2.181:4433` com impressão digital TLS SHA-256 fixada, preservação do idioma em upgrades MSI e regras automáticas no Windows Defender Firewall.

---

## Downloads (Windows x64 — PT-BR)

Baixe sempre a versão mais recente na aba [Releases (`Latest`)](https://github.com/FelipeMzero/airhand/releases/latest):

- **iRemote — Instalador completo / OTA (NSIS `.exe`):** `iRemote_<versão>_x64-setup.exe`
- **iRemote — Instalador corporativo / GPO (MSI `.msi`):** `iRemote_<versão>_x64_pt-BR.msi`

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

Suba ou atualize o servidor preservando os certificados em `./data/` (veja também o guia completo em [docs/atualizacao-docker.md](docs/atualizacao-docker.md)):

```bash
# Backup rápido dos certificados e banco de códigos fixos
cp -a data "../iremote-backup-$(date +%Y%m%d-%H%M%S)"

# Atualizar código e reconstruir a imagem local (sem puxar imagem upstream antiga)
git pull origin windows-msi-ptbr
docker stop airhand-server 2>/dev/null || true
docker rm airhand-server 2>/dev/null || true
docker compose up -d --build
docker compose logs -f
```

### 2. Console Web (`web/docker-compose.yml` + `web/.env`)

No diretório `web/` (ex.: `/opt/airhand/web`), configure `web/.env`:

```env
AIRHAND_SERVER=10.172.2.181:4433
AIRHAND_SERVER_FP=<sha256-do-log-do-servidor>
AIRHAND_NAME=iRemote Web
AIRHAND_WEB_PORT=443
# Senha local de contingência (opcional se usar LDAP; obrigatória se usar UNATTENDED_PASSWORD sem LDAP)
AIRHAND_WEB_PASSWORD=SuaSenhaWeb
# Pré-autoriza busca e acesso não supervisionado no console web
AIRHAND_UNATTENDED_PASSWORD=SuaSenhaForteAqui
AIRHAND_WEB_CERT_NAMES=localhost,10.172.2.181

# Opcional: login no Console Web com usuário e senha do Active Directory
AIRHAND_LDAP_URL=ldaps://dc01.empresa.local:636
AIRHAND_LDAP_BASE_DN=DC=empresa,DC=local
AIRHAND_LDAP_DOMAIN=EMCNET
AIRHAND_LDAP_ALLOWED_GROUP=TI-Admins
# AIRHAND_LDAP_CA_CERT=/data/ad-ca.pem
AIRHAND_LDAP_INSECURE_TLS=false
AIRHAND_WEB_SESSION_HOURS=12
```

Suba ou atualize o console web:

```bash
cd web
docker stop airhand-web 2>/dev/null || true
docker rm airhand-web 2>/dev/null || true
docker compose up -d --build
```

Acesse via navegador em `https://10.172.2.181`.

---

## Acesso Externo (Fora da Rede Local)

O iRemote usa **QUIC sobre UDP** e o console web usa **HTTPS TCP `443`**. O acesso externo é feito pelo **próprio servidor iRemote**, com fallback automático:

- **LAN primeiro**: o cliente tenta o servidor interno `10.172.2.181:4433`.
- **Fallback público automático**: quando a LAN não está acessível, o cliente usa o endereço público configurado em `DEFAULT_FALLBACK_SERVER` (`lr-anyone.tun.ply.gg:40204`), que aponta para o mesmo servidor iRemote via túnel **playit.gg**. O fallback só é anexado automaticamente quando o servidor configurado é o padrão; pode ser alterado em tempo de compilação com `AIRHAND_FALLBACK_SERVER`.
- **Nenhum programa extra**: não é necessário instalar um segundo aplicativo nem manter um servidor adicional.

O túnel playit.gg precisa estar ativo no servidor. Se preferir publicar diretamente:

1. **IP Público + DDNS + Port Forward:**
   - Encaminhe **`UDP 4433` → `10.172.2.181:4433`** (relay) e opcionalmente **`TCP 443` → `10.172.2.181:443`** (console web).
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
| `client/` | Aplicativo Desktop Tauri v2 + React (Windows Service multi-estação RDS, captura DXGI + GDI com cursor, teclado hover, DPAPI) |
| `docs/instalador-windows.md` | Guia detalhado de compilação e implantação silenciosa no Windows |
| `docs/atualizacao-docker.md` | Passo a passo seguro de atualização do servidor Docker preservando certificado e códigos fixos |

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
