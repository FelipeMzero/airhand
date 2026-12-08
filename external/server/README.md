# Servidor próprio iRemote Externo (`hbbs` + `hbbr`) com DNS na Cloudflare

O servidor público do RustDesk passou a exigir login (Google/GitHub) e limita conexões em produção.
Com este stack leve (`hbbs` + `hbbr`), você hospeda seu próprio servidor de ID e Relay — **sem login obrigatório**, com chave criptográfica exclusiva (`-k _`) e funcionando de qualquer rede externa.

## Papel da Cloudflare (importante!)

- **Cloudflare Proxy (nuvem laranja)** e **Cloudflare Tunnel (`cloudflared`) gratuito NÃO funcionam** para o protocolo nativo do RustDesk, pois ele usa **TCP bruto (21115–21117)** e **UDP (21116)**.
- Use a **Cloudflare como DNS (nuvem CINZA / "Somente DNS")** apontando um subdomínio (ex.: `rd.seudominio.com.br`) para o **IP público** do servidor onde o Docker abaixo estiver rodando.
- Se o IP público for dinâmico, ative o serviço `cloudflare-ddns` incluso neste `docker-compose.yml` (`PROXIED=false`), que mantém o registro `A` (nuvem cinza) sempre atualizado.

---

## Passo 1 — Escolher onde rodar o servidor (Linux com Docker)

Você precisa de **1 host Linux** com acesso público nas portas abaixo (consome ~30 MB de RAM):

- **Opção A — VPS na nuvem** (mais simples, não mexe no firewall do hospital): Oracle Cloud Always Free, Hetzner, DigitalOcean, Lightsail, etc.
- **Opção B — Servidor interno já existente** (ex.: o mesmo host Linux do `iremote-server` em `10.172.2.181`): requer **Port Forwarding (NAT)** no roteador/firewall da borda apontando para esse servidor.

### Portas necessárias no firewall / NAT
| Porta | Protocolo | Função |
|---|---|---|
| `21115` | TCP | Teste de NAT |
| `21116` | **TCP e UDP** | Registro de ID e Heartbeat (**obrigatório UDP!**) |
| `21117` | TCP | Relay (`hbbr`) quando P2P direto não fecha |

Exemplo de liberação no Ubuntu/Debian (`ufw`):
```bash
sudo ufw allow 21115:21117/tcp
sudo ufw allow 21116/udp
```

---

## Passo 2 — Configurar o DNS na Cloudflare

1. Acesse o painel da Cloudflare → selecione seu domínio → **DNS → Records**.
2. Clique em **Add record**:
   - **Type:** `A`
   - **Name:** `rd` (ficará `rd.seudominio.com.br`)
   - **IPv4 address:** IP público da VPS ou do link do hospital
   - **Proxy status:** **DNS only (nuvem CINZA — desativar o proxy laranja!)**
3. Salve.

---

## Passo 3 — Subir o servidor com Docker

Copie esta pasta (`external/server/`) para o servidor Linux e execute:

```bash
cp .env.example .env
nano .env
# Preencha RELAY_HOST=rd.seudominio.com.br
# Se o IP for dinâmico, preencha também CLOUDFLARE_API_TOKEN
```

Suba os containers:
```bash
# Com IP fixo:
docker compose up -d

# Com IP dinâmico (atualiza DNS cinza na Cloudflare automaticamente):
docker compose --profile ddns up -d
```

Obtenha a **chave pública** gerada automaticamente na pasta `./data`:
```bash
cat ./data/id_ed25519.pub
```

---

## Passo 4 — Configurar no iRemote

Em **Configurações → Rede externa (P2P / Rendezvous)**:
- **Servidor ID / Rendezvous:** `rd.seudominio.com.br`
- **Chave pública:** cole o conteúdo exato de `./data/id_ed25519.pub`
- Salve e clique em **Iniciar serviço** (se ainda estiver parado).

> **Dica:** Os dois lados (o PC acessado e o PC técnico que acessa) precisam apontar para o **mesmo servidor e mesma chave pública**.
