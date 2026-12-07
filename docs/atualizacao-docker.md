# Guia de Atualização do Servidor Docker (iRemote)

Este guia mostra como atualizar um servidor Docker **já em produção** (ex.: `/opt/airhand` em `10.172.2.181`) para a versão mais recente do **iRemote** **sem perder o certificado TLS** (impressão digital SHA-256) e **sem perder os códigos fixos** dos computadores já instalados.

> [!IMPORTANT]
> **Nunca apague a pasta `./data/`** (nem `web/data/`). É lá que ficam:
> - `data/cert.pem` e `data/key.pem` — garantem que a impressão digital SHA-256 (`98882041809c7cb51de34902a81c2d67b039d122cec9163fe85c629bf0e617d2`) continue exatamente igual para todos os clientes já instalados.
> - `data/airhand.db` — banco SQLite com todos os códigos de 6 dígitos fixos das máquinas.
> - `data/audit.jsonl` — log de auditoria estruturado (agora com rotação automática em `audit.jsonl.1`).
> - `web/data/controller-key.txt` — identidade criptográfica E2E do Console Web.

---

## 1. Fazer backup de segurança antes de atualizar

Conecte via SSH no servidor Docker e faça um backup rápido da pasta `data/` e dos arquivos `.env`:

```bash
cd /opt/airhand

# Backup com data/hora (preserva certificado, banco SQLite, auditoria e .env)
BACKUP_DIR="/opt/iremote-backup-$(date +%Y%m%d-%H%M%S)"
mkdir -p "$BACKUP_DIR"
cp -a data "$BACKUP_DIR/server-data"
cp -a .env "$BACKUP_DIR/server.env" 2>/dev/null || true
cp -a web/data "$BACKUP_DIR/web-data" 2>/dev/null || true
cp -a web/.env "$BACKUP_DIR/web.env" 2>/dev/null || true
ls -lh "$BACKUP_DIR"
```

---

## 2. Baixar as atualizações do repositório

```bash
cd /opt/airhand
git fetch origin
git checkout windows-msi-ptbr
git pull origin windows-msi-ptbr
```

> **Atenção:** Se você tinha feito alguma edição local no `docker-compose.yml` antigo (que puxava `ghcr.io/sqlpxc/...`), guarde ou limpe a mudança local (`git stash`) antes do `git pull`. O novo `docker-compose.yml` já compila localmente a imagem `iremote-server:local` e nunca baixa a imagem upstream antiga por engano.

---

## 3. Conferir o `.env` (100% compatível com variáveis existentes)

Seu arquivo `.env` atual com `AIRHAND_*` **continua funcionando sem precisar renomear nada** (o servidor agora aceita tanto `IREMOTE_*` quanto `AIRHAND_*`).

Novas opções recomendadas disponíveis para adicionar ao `.env` do **Servidor Relay** (`/opt/airhand/.env`):

```env
# ── Novas opções desta atualização ──
# Limite em MB antes de rotacionar automaticamente o audit.jsonl -> audit.jsonl.1 (padrão: 20)
AIRHAND_AUDIT_MAX_MB=20

# Se usar LDAPS (ldaps://dc01.empresa.local:636) com CA interna corporativa,
# copie o certificado PEM da CA para ./data/ad-ca.pem e informe:
# AIRHAND_LDAP_CA_CERT=/data/ad-ca.pem
# (Agora o cliente LDAPS também confia nas CAs do sistema quando AIRHAND_LDAP_INSECURE_TLS=false)
```

Novas opções disponíveis para o **Console Web** (`/opt/airhand/web/.env`):

```env
# Duração da sessão autenticada no Console Web em horas (padrão: 12h)
AIRHAND_WEB_SESSION_HOURS=12

# Se usar proxy reverso (Nginx/Traefik/Cloudflare) fazendo HTTPS na frente do container:
# AIRHAND_WEB_ALLOW_HTTP=true
# (Caso contrário, deixe false — o Console Web redireciona HTTP remoto para HTTPS automaticamente)

# IMPORTANTE: se definir AIRHAND_UNATTENDED_PASSWORD no Console Web,
# configure também AIRHAND_WEB_PASSWORD e/ou AIRHAND_LDAP_URL para proteger o acesso.
```

---

## 4. Recompilar e atualizar o Servidor Relay (QUIC UDP 4433)

> [!NOTE]
> Se o container anterior se chamava `airhand-server` e o novo se chama `iremote-server`, o comando `docker compose down` para o container antigo **sem remover `./data`** e evita conflito na porta `4433/udp`.

```bash
cd /opt/airhand

# Para o container antigo (se ainda estiver rodando com o nome antigo)
docker stop airhand-server 2>/dev/null || true
docker rm airhand-server 2>/dev/null || true

# Compila a nova imagem local e sobe o servidor
docker compose up -d --build
```

Verifique nos logs que o **fingerprint SHA-256 permaneceu idêntico** e que o servidor e o LDAP/AD subiram sem erros:

```bash
docker compose logs --tail=50
docker compose logs | grep -i "fingerprint"
```

Saída esperada:
- `Certificate SHA-256 fingerprint: 98882041809c7cb51de34902a81c2d67b039d122cec9163fe85c629bf0e617d2` (igual ao anterior!)
- `iRemote server started on udp://0.0.0.0:4433...`
- `unattended access & host directory search: enabled`
- `Active Directory / LDAP integration: enabled` (se configurado)
- `Active Directory directory sync completed` (com paginação RFC 2696 para >1.000 computadores/usuários)

---

## 5. Recompilar e atualizar o Console Web (se utilizado)

```bash
cd /opt/airhand/web

# Remove container antigo se houver mudança de nome
docker stop airhand-web 2>/dev/null || true
docker rm airhand-web 2>/dev/null || true

# Compila o frontend React + servidor web e sobe o container
docker compose up -d --build
docker compose logs --tail=30
```

> **Nota de segurança:** Como o Console Web agora usa **sessões aleatórias de 256 bits por usuário** (em vez de cookie fixo), quem estava logado antes precisará autenticar uma vez novamente no navegador. Para sair a qualquer momento, clique em **Configurações → Sobre → Encerrar sessão** (ou acesse `/logout`).

---

## 6. Checklist de validação pós-atualização

1. **Clientes já instalados**: verifique no ícone da bandeja do iRemote em uma máquina cliente que o status voltou para **Online** com o mesmo código de 6 dígitos.
2. **Conexão por código do usuário**: teste conectar digitando o código de 6 dígitos + **código de pareamento** exibido na tela do outro usuário.
3. **Conexão por senha não supervisionada / AD**: teste conectar usando a senha global do servidor (`AIRHAND_UNATTENDED_PASSWORD`) ou credencial do Active Directory (`usuario:senha`).
4. **Busca por IP / Hostname no app instalado**: na tela inicial do iRemote instalado no Windows, use tanto a aba **IP / Hostname** quanto a seção **Buscar computadores e estações** pesquisando por IP local, nome do PC, estação RDS ou nome do usuário no AD.
5. **Log de auditoria**:
   ```bash
   tail -n 10 /opt/airhand/data/audit.jsonl
   ```

---

## 7. Rollback rápido (caso precise voltar atrás)

```bash
cd /opt/airhand
docker compose down
# Restaure o commit anterior se necessário:
# git checkout <commit-anterior>
# docker compose up -d --build
# E se precisar restaurar os dados do backup:
# cp -a "$BACKUP_DIR/server-data/." ./data/
```
