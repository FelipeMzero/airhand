# iRemote Externo (Integração RustDesk — Sem Servidor Próprio)

Esta pasta contém os scripts de customização e empacotamento do **iRemote Externo**, baseado em [`https://github.com/rustdesk/rustdesk.git`](https://github.com/rustdesk/rustdesk.git), voltado para suporte remoto **fora da rede corporativa sem necessidade de servidor próprio** (utilizando a rede pública / P2P do RustDesk).

## Arquivos

- [`apply-branding.ps1`](./apply-branding.ps1): aplica a identidade institucional HRMJ / ISMS e limpa variáveis de servidor privado ao compilar a partir do código-fonte do RustDesk.
- [`iremote-externo.nsi`](./iremote-externo.nsi): script NSIS em Português (Brasil) que empacota o executável Windows x64 em `iRemote-Externo_<VERSAO>_x64-setup.exe`, instala em `C:\Program Files\iRemote Externo\iRemoteExterno.exe`, cria atalhos e configura o Firewall do Windows.

## Integração com o iRemote Local

O botão **Acesso Externo** na barra superior do **iRemote Local** detecta automaticamente `C:\Program Files\iRemote Externo\iRemoteExterno.exe` (ou `RustDesk\rustdesk.exe`) e permite abrir com 1 clique ou baixar e instalar diretamente do último Release do fork `FelipeMzero/airhand` (com verificação SHA-256).
