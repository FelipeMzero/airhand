# iRemote — Acesso Remoto Corporativo de Baixa Latência

O **iRemote** é uma solução de acesso remoto de alto desempenho baseada em **QUIC (UDP)** com criptografia ponta a ponta **Noise**, codificação por hardware (**AV1 / HEVC / H.264**), áudio, sincronização de área de transferência (texto, imagens/capturas de tela e arquivos), terminal remoto e suporte nativo a ambientes corporativos **Windows & Windows Server (RDS / Terminal Services)** com integração **LDAP / Active Directory**.

---

## Principais Recursos

- **Duas Versões Windows (x64 + x86)**:
  - **iRemote Local (Corporativo / AD / LAN)**: disponível para x64 e x86. x64 inclui motor P2P embutido (RustDesk) para acesso externo sem servidor próprio. x86 mododo local/AD/LAN apenas (sem motor P2P — RustDesk só publica x64/aarch64, sem 32-bit).
  - **iRemote Externo (baseado no RustDesk)**: disponível apenas para **Windows x64**. instalador Windows dedicado para suporte remoto **externo sem precisar de servidor próprio** (rede pública/P2P), acessível pelo botão **Acesso Externo** diretamente no topo do iRemote Local (com download e verificação SHA-256 em 1 clique). Note: iRemote x86 não inclui esse recurso.
- **Três Modos de Autorização de Conexão**:
  - **Senha de Acesso Não Supervisionado**: senha global do servidor, credencial do Active Directory (`usuario:senha`) ou **senha local opcional** (para conexões LAN diretas sem servidor);
  - **Aceite Interativo pelo Usuário Remoto**: popup em destaque na tela da máquina alvo com **Aceitar uma vez**, **Aceitar e lembrar** ou **Recusar** (com contagem regressiva de 45s e código de segurança);
  - **Código de Pareamento de 6 Dígitos**: código exibido na tela do outro usuário.
- **Privacidade, LGPD e Aviso de Conexão (HRMJ / ISMS)**:
  - **Política de Privacidade e LGPD** completa em **Configurações → Sobre**, com finalidade do acesso remoto, dados acessados, base legal, segurança/auditoria, compartilhamento, retenção, direitos do titular e contato do DPO, sob as diretrizes da **ISMS** do HRMJ.
  - **Aviso de 5 segundos em tela cheia** na máquina que será controlada antes de cada sessão remota (desktop ou terminal), com nome do controlador, código de segurança e contagem regressiva. A sessão só começa depois da contagem; o usuário pode interromper pelo ícone do iRemote na bandeja do sistema.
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

## Downloads (Windows x86 e x64 — PT-BR)

Baixe sempre a versão mais recente na aba [Releases (`Latest`)](https://github.com/FelipeMzero/airhand/releases/latest):

### iRemote Local

- **x64 — Instalador completo / OTA (NSIS `.exe`):** `iRemote_<versão>_x64-setup.exe`
- **x64 — Instalador corporativo / GPO (MSI `.msi`):** `iRemote_<versão>_x64_pt-BR.msi`
- **x86 — Instalador completo / OTA (NSIS `.exe`):** `iRemote_<versão>_x86-setup.exe` (modo local/AD/LAN, sem motor P2P embutido)
- **x86 — Instalador corporativo / GPO (MSI `.msi`):** `iRemote_<versão>_x86_pt-BR.msi` (modo local/AD/LAN, sem motor P2P embutido)

*iRemote x86 não inclui o motor RustDesk P2P embutido (somente x64 e aarch64 são publicados).*

### iRemote Externo (baseado no RustDesk — somente x64)

- **x64 — Instalador sem servidor (NSIS `.exe`):** `iRemote-Externo_<versão>_x64-setup.exe`
*x86: não disponível (motor RustDesk 32-bit não publicado).*

Consulte [docs/instalador-windows.md](docs/instalador-windows.md) para parâmetros de implantação silenciosa (`/S /AllUsers /SERVER=... /VDD /NOUSBIP`) e para a nova opção `-Architectures` do script de build (`x64`, `x86` ou `x64,x86`).

> **Versão mínima suportada:** Windows 7 (com WebView2 Runtime) para x64 e x86. O Windows XP requer um caminho de código separado ("modo legado") que ainda não está implementado nesta branch.

---

## Configuração do Servidor Docker + LDAP / Active Directory

### 1. Servidor Relay (`docker-compose.yml` + `.env`)

No diretório do servidor (ex.: `/opt/airhand`), configure o arquivo `.env`:

```env
AIRHAND_VERSION=0.4.13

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

# Frontend (TypeScript, i18n PT-BR, input hover, console e build)
cd client && npm test && npm run build
```

## Histórico desta branch (`windows-msi-ptbr`)

Esta branch mantém o fork [`FelipeMzero/airhand`](https://github.com/FelipeMzero/airhand) com foco em **Windows x64 corporativo**, instaladores **PT-BR (MSI/NSIS)**, **OTA automático** e integração **HRMJ / ISMS**. Todo push na branch dispara o workflow [`.github/workflows/windows-msi.yml`](.github/workflows/windows-msi.yml), que calcula a próxima versão patch, testa, gera os bundles e publica a release com tag e `SHA256SUMS.txt`.

### Privacidade / LGPD e aviso de conexão (v0.4.12)

- **Política de Privacidade e LGPD** dentro de **Configurações → Sobre**, com texto completo em PT-BR: finalidade, dados e informações acessadas, base legal (LGPD — Lei nº 13.709/2018), segurança e auditoria, compartilhamento, retenção/eliminação, direitos do titular, responsabilidades do usuário e contato do DPO, sob as diretrizes da **ISMS** do HRMJ.
- **Aviso de conexão remota iminente** na máquina controlada: overlay em tela cheia com nome do controlador, código de segurança, contagem regressiva de **5 segundos** e aviso de privacidade/ISMS. A sessão **só começa depois da contagem**, tanto para **controle de tela** quanto para **terminal remoto**. A janela do iRemote é trazida para frente automaticamente.
- Arquivos principais:
  - `client/src/lib/privacy-policy.ts` — texto da política;
  - `client/src/components/IncomingWarningOverlay.tsx` — aviso em tela cheia;
  - `client/src-tauri/src/host/gate.rs` — publica/limpa o aviso e aguarda os 5 segundos;
  - `client/src-tauri/src/host/session.rs` e `client/src-tauri/src/host/terminal/mod.rs` — bloqueiam o início da sessão até o aviso terminar;
  - `client/src-tauri/src/lib.rs` — abre/focaliza a janela quando o aviso aparece;
  - `client/src/locales/pt.ts` e `client/src/styles.css` — textos e estilos.

### Correções incluídas na v0.4.11

| Correção | Detalhes |
|---|---|
| **i18n somente PT-BR** | O fallback de idioma passou a ser sempre `pt` (antes caía para `en`). Testes e comentários de `client/tests/i18n.test.ts` e `client/src/lib/i18n.ts` alinhados ao PT-BR como único idioma suportado. |
| **Tauri 2.13.0** | `@tauri-apps/api` e `@tauri-apps/cli` fixados em `^2.13.0` no `client/package.json` + `package-lock.json`, alinhados ao crate Rust `tauri` 2.13.0 do `Cargo.lock`. |
| **`kbd_hook` (Windows)** | Corrigida a liberação de teclas ao soltar fora da área remota (`take_remote_release` antes de `clear_swallowed`), sem perder o `PassAndReleaseAll`. Novo teste de regressão `releasing_non_swallowed_key_outside_remote_area_still_sends_release_all`. |
| **Download do usbip-win2** | `client/scripts/fetch-usbip-win2.mjs` agora tenta **6 vezes** com backoff exponencial (5s, 10s, 20s, 40s, 80s) para tolerar 503 transitório do GitHub Releases; anotação TypeScript inválida removida do arquivo `.mjs`. |
| **Workflow de build** | `prepare-release` calcula a versão patch, `build-iremote` roda `npm ci`, testes do client, testes Rust (proto/link), bundle do RustDesk, `npx tauri build --bundles msi,nsis` e testes `--release` do `kbd_hook`/`external`; `publish-release` publica os assets e o `SHA256SUMS.txt`. |

### Release v0.4.12 (10/12/2026) — Privacidade/LGPD + aviso de 5s

- **Workflow run:** [48604957481](https://github.com/FelipeMzero/airhand/actions/runs/48604957481) — conclusão **success** (~16 min).
- **Commit:** `57c4216` (`Add LGPD privacy policy and 5s incoming connection warning`).
- **Release:** [v0.4.12](https://github.com/FelipeMzero/airhand/releases/tag/v0.4.12) — `iRemote v0.4.12 (Windows — HRMJ / ISMS)`, publicada como **Latest**, sem draft/prerelease.

| Asset | Tamanho |
|---|---|
| `iRemote_0.4.12_x64-setup.exe` (NSIS/OTA) | 54.480.516 bytes |
| `iRemote_0.4.12_x64_pt-BR.msi` (GPO) | 43.058.414 bytes |
| `SHA256SUMS.txt` | 190 bytes |

```text
b618ee7f972c4e862721fb75a488a44cbb54e85e99f760a8fd372b708d4577df  iRemote_0.4.12_x64-setup.exe
05a153470ea5e89c7686c88345ffb0fe6661fad413c37612a525e30ee1a2211b  iRemote_0.4.12_x64_pt-BR.msi
```

### Release v0.4.11 (10/12/2026)

- **Workflow run:** [48590490972](https://github.com/FelipeMzero/airhand/actions/runs/48590490972) — conclusão **success** (~28 min).
- **Commit:** `4667a4c` (`Refine kbd_hook release logic and add regression test`).
- **Release:** [v0.4.11](https://github.com/FelipeMzero/airhand/releases/tag/v0.4.11) — publicada como **Latest** na época, sem draft/prerelease.

| Asset | Tamanho |
|---|---|
| `iRemote_0.4.11_x64-setup.exe` (NSIS/OTA) | 54.472.424 bytes |
| `iRemote_0.4.11_x64_pt-BR.msi` (GPO) | 43.058.414 bytes |
| `SHA256SUMS.txt` | 190 bytes |

```text
a556b6759f10cecfb0a81f8b96168bf3622c112a7fa69036451f1b0822fdd8f7  iRemote_0.4.11_x64-setup.exe
50674487d37ee79f88ac2d49834f31dff848ff21b6e59bd64d2cd07665dab108  iRemote_0.4.11_x64_pt-BR.msi
```

O único aviso do CI é a deprecação do Node 20 nas actions (`checkout@v4`, `upload-artifact@v4`, `setup-node@v4`, `download-artifact@v4`), que é apenas um annotation e não afeta a build.

### Validação

- `cd client && npm test` → **144 testes passando** (typecheck + testes do client).
- `node --check client/scripts/fetch-usbip-win2.mjs` → OK.
- Testes Rust de `kbd_hook` e `external` executados no CI com `cargo test --release --lib`.
- Localmente, `cargo test` pode falhar por falta de `cmake` (build script do `opusic-sys`); o CI possui `cmake` e valida os testes Rust.

### Notas operacionais locais (não versionadas)

- `build-windows.ps1` é um auxiliar local de build e pode conter ajustes locais não commitados (ex.: `pause` no final).
- `external/USBip-0.9.8.1-x64.exe` é baixado localmente para o bundle; **não** é versionado. SHA-256 conferido: `38cad6d4432b52d5bb9409d9ad03b72fdffc4ada4cd3a48fbeca1a2752a8518a`.

---

## Licença

MIT
