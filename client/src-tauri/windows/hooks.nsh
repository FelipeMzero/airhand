; Ganchos do instalador Windows (NSIS) do iRemote — Tauri v2 (bundle.windows.nsis.installerHooks).
;
; Idioma: Português (Brasil) — LCID 1046 (correspondente a "PortugueseBR" em tauri.windows.conf.json).
; Servidor padrão compilado no cliente: 10.172.2.181:4433 (UDP / QUIC).
;
; Modos de instalação (installMode = both, MultiUser.nsh):
; * Para todos os usuários (AllUsers): requer permissão de administrador e instala em Arquivos de Programas
;   (.onVerifyInstDir). O host roda como serviço do Windows (LocalSystem), permitindo controlar tela de bloqueio,
;   tela de login e avisos de UAC, além de adicionar automaticamente as regras no Firewall do Windows.
; * Apenas para o usuário atual (CurrentUser): não requer administrador e instala em %LOCALAPPDATA%\Programs.
;   Não há serviço do sistema; o host roda junto ao ícone da bandeja do usuário.
;
; Parâmetros de linha de comando suportados pelo instalador Windows (úteis para implantação silenciosa com /S):
;   /AllUsers | /CurrentUser   Define o modo de instalação sem perguntar
;   /SERVER=host:porta         Define o servidor de retransmissão (padrão: 10.172.2.181:4433)
;   /SERVER_FP=<sha256>        Define a impressão digital SHA-256 do certificado do servidor (opcional)
;   /LANG=pt|en|zh             Define o idioma inicial do aplicativo (padrão na instalação nova: pt)
;   /AUTOSTART | /NOAUTOSTART  Ativa ou desativa a inicialização automática com o Windows
;   /NOLOCKONEND               Desativa o bloqueio de tela ao encerrar o controle remoto
;   /NOTERMINAL                Desativa o terminal remoto neste computador
;   /VDD | /NOVDD              Instala ou ignora o driver de monitor virtual (MttVDD) sem perguntar
;   /USBIP | /NOUSBIP          Instala ou ignora o driver de controles e microfone (usbip-win2) sem perguntar
;   /NOFIREWALL                Não cria regras automáticas no Firewall do Windows (modo AllUsers)
;   /S                         Instalação silenciosa (sem interface gráfica)
;   /P                         Instalação passiva (usada pelo atualizador automático)
;
; Observação: este arquivo é incluído antes de o template do Tauri declarar páginas, ${UNINSTKEY}, idiomas e
; $MultiUser.InstallMode. Por isso as funções definidas no topo usam as constantes AIRHAND_* e o ID 1046
; diretamente; já os macros NSIS_HOOK_* são expandidos dentro das seções finais, onde tudo está disponível.

!define AIRHAND_DEFAULT_SERVER "10.172.2.181:4433"
!define AIRHAND_UNINSTKEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\iRemote"
!define AIRHAND_RUNKEY "Software\Microsoft\Windows\CurrentVersion\Run"
!define AIRHAND_USERKEY "Software\Airhand"
!define AIRHAND_STARTUPKEY "Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run"
!define AIRHAND_VDDKEY "Software\Airhand\VirtualDisplay"

!include nsDialogs.nsh
!include WinVer.nsh

; Driver usbip-win2 (baixado antes do empacotamento por scripts/fetch-usbip-win2.mjs, se disponível)
!if /FileExists "${__FILEDIR__}\usbip\usbip-win2-setup.exe"
  !if /FileExists "${__FILEDIR__}\usbip\usbip-win2.nsh"
    !include "${__FILEDIR__}\usbip\usbip-win2.nsh"
    !define AIRHAND_USBIP_SETUP "${__FILEDIR__}\usbip\usbip-win2-setup.exe"
  !endif
!endif
!define AIRHAND_USBIP_UNINSTKEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\{199505b0-b93d-4521-a8c7-897818e0205a}_is1"

; 1: processo já elevado como administrador
Var AirhandAdmin
; Instalação pré-existente (ou a que pertence ao desinstalador): AllUsers / CurrentUser / vazio
Var AirhandExisting
; 1: bandeja estava aberta nesta sessão antes da atualização; reabrir ao concluir
Var AirhandRelaunch
; Argumentos extras repassados ao airhand.exe --install / --install-user
Var AirhandInstallArgs

; ───────────────────────────── Textos em Português (Brasil) — 1046 ─────────────────────────────

LangString AirhandWelcomeTitle 1046 "Bem-vindo ao instalador do iRemote"
LangString AirhandWelcomeText 1046 "Este assistente instalará ou atualizará automaticamente o iRemote (Interno AD/LAN + Externo P2P) e todos os seus componentes integrados neste computador.$\r$\n$\r$\nNa próxima tela você verá os Termos de Instalação detalhando tudo o que será instalado e configurado automaticamente, sem perguntas extras durante o processo.$\r$\n$\r$\nSe o iRemote já estiver instalado, ele será atualizado mantendo suas configurações atuais.$\r$\n$\r$\nClique em Próximo para ler os termos e continuar."
!define MUI_WELCOMEPAGE_TITLE "$(AirhandWelcomeTitle)"
!define MUI_WELCOMEPAGE_TEXT "$(AirhandWelcomeText)"

LangString AirhandLicenseTitle 1046 "Termos de Instalação — O que será instalado"
LangString AirhandLicenseSub 1046 "Confira tudo o que será instalado e configurado automaticamente neste computador."
LangString AirhandLicenseTop 1046 "Leia o resumo abaixo com todos os serviços, drivers e configurações que serão aplicados automaticamente:"
LangString AirhandLicenseBottom 1046 "Ao clicar em Concordo, você aceita estes termos e autoriza a instalação automática completa do iRemote."
LangString AirhandLicenseBtn 1046 "&Concordo"
!define MUI_PAGE_HEADER_TEXT "$(AirhandLicenseTitle)"
!define MUI_PAGE_HEADER_SUBTEXT "$(AirhandLicenseSub)"
!define MUI_LICENSEPAGE_TEXT_TOP "$(AirhandLicenseTop)"
!define MUI_LICENSEPAGE_TEXT_BOTTOM "$(AirhandLicenseBottom)"
!define MUI_LICENSEPAGE_BUTTON "$(AirhandLicenseBtn)"

LangString AirhandFinishTitle 1046 "Instalação do iRemote concluída"
LangString AirhandFinishText 1046 "O iRemote foi instalado e configurado completamente no seu computador.$\r$\n$\r$\n• Servidor interno: ${AIRHAND_DEFAULT_SERVER}$\r$\n• Acesso externo P2P (ID de 9 dígitos): Integrado e pronto para uso$\r$\n• O iRemote fica disponível no ícone da bandeja do sistema (perto do relógio).$\r$\n$\r$\nClique em Concluir para fechar o instalador."
!define MUI_FINISHPAGE_TITLE "$(AirhandFinishTitle)"
!define MUI_FINISHPAGE_TEXT "$(AirhandFinishText)"

; Página de modo de instalação (MultiUser.nsh)
LangString AirhandModeTop 1046 "Para todos os usuários (recomendado): o iRemote roda como serviço do Windows, permitindo controlar a tela de bloqueio, a tela de login e os avisos de UAC — mesmo antes de alguém entrar na conta. Também configura o Firewall do Windows automaticamente.$\r$\n$\r$\nApenas para mim: não exige permissão de administrador, mas não controla a tela de login, tela de bloqueio nem janelas executadas como administrador."
LangString AirhandModeAllUsers 1046 "Instalar para todos os usuários (recomendado)"
LangString AirhandModeCurrentUser 1046 "Instalar apenas para mim"
!define MULTIUSER_INSTALLMODEPAGE_TEXT_TOP "$(AirhandModeTop)"
!define MULTIUSER_INSTALLMODEPAGE_TEXT_ALLUSERS "$(AirhandModeAllUsers)"
!define MULTIUSER_INSTALLMODEPAGE_TEXT_CURRENTUSER "$(AirhandModeCurrentUser)"
!define MULTIUSER_PAGE_CUSTOMFUNCTION_PRE AirhandModePagePre

; Página de escolha da pasta de instalação
LangString AirhandDirTop 1046 "Ao instalar para todos os usuários, o iRemote deve ficar em Arquivos de Programas (Program Files), pois o serviço do sistema roda como SYSTEM. Ao instalar apenas para você, escolha uma pasta fora de Arquivos de Programas e Windows, onde sua conta tenha permissão de gravação."
!define MUI_DIRECTORYPAGE_TEXT_TOP "$(AirhandDirTop)"

; Diálogos de elevação, instalação e erros
LangString AirhandAskAllUsers 1046 "Deseja instalar o iRemote para todos os usuários deste computador?$\r$\n$\r$\nPara todos os usuários (recomendado): o iRemote roda como serviço do Windows, permitindo controlar a tela de bloqueio, tela de login e avisos de UAC. Exige permissão de administrador.$\r$\n$\r$\nApenas para você: não exige administrador, mas esses recursos ficam indisponíveis e janelas administrativas só podem ser visualizadas.$\r$\n$\r$\nClique em $\"Sim$\" para instalar para todos os usuários, ou $\"Não$\" para instalar apenas para você."
LangString AirhandUpgradeNeedsAdmin 1046 "O iRemote já está instalado para todos os usuários neste computador. Atualizar ou reinstalar requer permissão de administrador.$\r$\n$\r$\nClique em OK e confirme a solicitação de administrador do Windows."
LangString AirhandNoAdmin 1046 "Permissão de administrador não concedida. O instalador será encerrado."
LangString AirhandUninstallNeedsAdmin 1046 "Desinstalar o iRemote instalado para todos os usuários requer permissão de administrador."
LangString AirhandUserFailed 1046 "Não foi possível concluir a configuração do iRemote para este usuário (código $0). O iRemote pode não iniciar corretamente."
LangString AirhandServiceFailed 1046 "Não foi possível instalar o serviço do iRemote no Windows (código $0). Este computador não poderá ser controlado remotamente."

; Driver de monitor virtual (MttVDD)
LangString AirhandAskVdd 1046 "Deseja instalar o driver de monitor virtual (MttVDD)?$\r$\n$\r$\nCom ele instalado:$\r$\n• Este computador pode ser controlado remotamente mesmo com o monitor desligado ou sem monitor conectado;$\r$\n• O controlador pode ativar o modo privacidade (apaga os monitores físicos e bloqueia teclado e mouse locais).$\r$\n$\r$\nO driver é do projeto de código aberto Virtual Display Driver (licença MIT) e permanece desativado até ser necessário. O Windows pode perguntar se deseja instalar software de dispositivo da $\"SignPath Foundation$\": clique em Instalar.$\r$\n$\r$\nVocê também pode instalá-lo depois executando airhand.exe --install-vdd como administrador e removê-lo ao desinstalar o iRemote."
LangString AirhandVddFailed 1046 "Não foi possível instalar o driver de monitor virtual: o controle com monitor desligado e o modo privacidade ficarão indisponíveis.$\r$\n$\r$\nVocê pode tentar novamente depois executando airhand.exe --install-vdd como administrador."
LangString AirhandVddForeign 1046 "Este computador já possui o Virtual Display Driver usado por outro programa (como Sunshine). O iRemote não o modificará, portanto o modo privacidade e o controle com monitor desligado não serão usados pelo iRemote."
LangString AirhandVddPageTitle 1046 "Driver de monitor virtual"
LangString AirhandVddPageSubtitle 1046 "Escolha se deseja removê-lo também"
LangString AirhandVddPageText 1046 "O driver de monitor virtual (Virtual Display Driver) foi instalado junto com o iRemote para permitir controle com monitor desligado e modo privacidade.$\r$\n$\r$\nEle permanece desativado e invisível quando fora de uso. Mantendo-o instalado, futuras reinstalações do iRemote não precisarão instalá-lo novamente; você também pode removê-lo depois em $\"Adaptadores de vídeo$\" no Gerenciador de Dispositivos."
LangString AirhandVddRemove 1046 "Remover também o driver de monitor virtual"

; Driver de controles e microfone (usbip-win2)
LangString AirhandAskUsbip 1046 "Deseja instalar o driver de controles e microfone (usbip-win2)?$\r$\n$\r$\nCom ele instalado, controles (gamepads) conectados no dispositivo controlador aparecem neste computador como controles Xbox 360 com suporte a vibração, e o microfone remoto aparece como o dispositivo de gravação $\"iRemote Microphone$\" para reuniões e ditado por voz.$\r$\n$\r$\nO usbip-win2 é um driver USB/IP gratuito e de código aberto (licença BSD, assinado pela Microsoft), instalado como programa separado (removível em Configurações → Aplicativos). Durante a instalação, dispositivos USB (teclado, mouse…) podem desconectar por 1 ou 2 segundos; recomenda-se reiniciar o computador depois.$\r$\n$\r$\nSe pular agora, basta executar o instalador do iRemote novamente no futuro."
LangString AirhandUsbipNeedsAdmin 1046 "A instalação deste driver exige permissão de administrador: o Windows solicitará sua confirmação."
LangString AirhandUsbipFailed 1046 "Não foi possível instalar o usbip-win2 (código $0). Este computador não receberá controles nem microfone remoto por enquanto.$\r$\n$\r$\nVocê pode executar o instalador do iRemote novamente depois ou baixar o driver em github.com/vadimgrn/usbip-win2/releases."

; Mensagens de progresso (DetailPrint)
LangString AirhandDetailStopping 1046 "Encerrando instância anterior do iRemote…"
LangString AirhandDetailUpdatingVdd 1046 "Atualizando driver de monitor virtual…"
LangString AirhandDetailInstallingVdd 1046 "Instalando driver de monitor virtual…"
LangString AirhandDetailInstallingUsbip 1046 "Instalando driver usbip-win2 (controles e microfone)…"
LangString AirhandDetailUsbipDone 1046 "Driver usbip-win2 instalado com sucesso."
LangString AirhandDetailUsbipCancelled 1046 "Instalação do usbip-win2 cancelada pelo usuário."
LangString AirhandDetailUsbipFailed 1046 "Falha ao instalar o driver usbip-win2 ($0)."
LangString AirhandDetailFirewall 1046 "Configurando regras do Firewall do Windows para o iRemote…"
LangString AirhandDetailInstallUser 1046 "Configurando o iRemote para o usuário atual…"
LangString AirhandDetailInstallService 1046 "Instalando e iniciando o serviço do iRemote no Windows…"
LangString AirhandDetailExternalService 1046 "Configurando serviço integrado de acesso externo P2P (ID de 9 dígitos)…"
LangString AirhandDetailVddSkipped 1046 "Driver de monitor virtual não aplicado nesta máquina (código $0); recursos principais continuam normais."
LangString AirhandDetailRemoving 1046 "Removendo serviço e registros do iRemote…"
LangString AirhandDetailRemovingVdd 1046 "Removendo driver de monitor virtual…"

; ───────────────────────────── Instalador ─────────────────────────────

!define MUI_CUSTOMFUNCTION_GUIINIT AirhandGuiInit
Function AirhandGuiInit
  System::Call 'kernel32::SetEnvironmentVariableW(w "AIRHAND_UPGRADE", w "1")'
  Push $0
  ClearErrors
  ${GetOptions} $CMDLINE "/P" $0
  ${If} ${Errors}
    Call AirhandShareVersion
    Call AirhandChooseMode
  ${Else}
    ; Instalação passiva (/P): não exibe prompts; exige elevação se já instalado para AllUsers
    Call AirhandBindInstall
    ${If} $AirhandExisting == "AllUsers"
    ${AndIf} $AirhandAdmin != 1
      SetErrorLevel 740 ; ERROR_ELEVATION_REQUIRED
      Quit
    ${EndIf}
  ${EndIf}
  Call AirhandCheckRunning
  Pop $0
FunctionEnd

; Verifica se o processo tem permissão de administrador (igual ao MultiUser.nsh)
!macro AIRHAND_CHECK_ADMIN UN
Function ${UN}AirhandCheckAdmin
  Push $0
  UserInfo::GetAccountType
  Pop $0
  StrCpy $AirhandAdmin 0
  ${If} $0 == "Admin"
  ${OrIf} $0 == "Power"
    StrCpy $AirhandAdmin 1
  ${EndIf}
  Pop $0
FunctionEnd
!macroend
!insertmacro AIRHAND_CHECK_ADMIN ""
!insertmacro AIRHAND_CHECK_ADMIN "un."

; Detecta instalação prévia e vincula o modo de instalação correspondente
Function AirhandBindInstall
  Push $0
  Call AirhandCheckAdmin
  StrCpy $AirhandExisting ""
  ReadRegStr $0 HKLM "${AIRHAND_UNINSTKEY}" "UninstallString"
  ${If} $0 != ""
    StrCpy $AirhandExisting "AllUsers"
    ${If} $AirhandAdmin == 1
      Call MultiUser.InstallMode.AllUsers
    ${EndIf}
  ${Else}
    ReadRegStr $0 HKCU "${AIRHAND_UNINSTKEY}" "UninstallString"
    ${If} $0 != ""
      StrCpy $AirhandExisting "CurrentUser"
      Call MultiUser.InstallMode.CurrentUser
    ${EndIf}
  ${EndIf}
  Pop $0
FunctionEnd

; Escolha automática do modo de instalação (sem perguntar ao usuário):
; instala/atualiza sempre para Todos os Usuários (serviço do Windows), a menos que /CurrentUser seja passado explicitamente.
Function AirhandChooseMode
  Call AirhandBindInstall
  Push $0
  ClearErrors
  ${GetOptions} $CMDLINE "/CurrentUser" $0
  ${IfNot} ${Errors}
    Call MultiUser.InstallMode.CurrentUser
    Pop $0
    Return
  ${EndIf}
  Pop $0
  ${If} $AirhandExisting == "CurrentUser"
    ; Mantém instalação existente somente do usuário ao atualizar
    Return
  ${EndIf}
  ${If} $AirhandAdmin != 1
    ; Eleva diretamente via UAC sem pop-ups extras perguntando modo
    Call AirhandRelaunchElevated
  ${Else}
    Call MultiUser.InstallMode.AllUsers
  ${EndIf}
FunctionEnd

; Reexecuta o instalador com elevação (UAC) preservando os parâmetros originais
Function AirhandRelaunchElevated
  ${GetParameters} $0
  ClearErrors
  ExecShell "runas" "$EXEPATH" "$0 /AllUsers"
  ${If} ${Errors}
    MessageBox MB_ICONEXCLAMATION "$(AirhandNoAdmin)"
  ${EndIf}
  Quit
FunctionEnd

; Oculta a página de seleção de modo (instalação automática completa conforme Termos de Instalação)
Function AirhandModePagePre
  Abort
FunctionEnd

; Define RESULT = 1 se $INSTDIR estiver dentro de DIR (case-insensitive)
!macro AIRHAND_UNDER RESULT DIR
  Push $R0
  Push $R1
  StrLen $R0 "${DIR}\"
  StrCpy $R1 $INSTDIR $R0
  StrCpy ${RESULT} 0
  ${IfThen} $R1 == "${DIR}\" ${|} StrCpy ${RESULT} 1 ${|}
  Pop $R1
  Pop $R0
!macroend

; Valida o diretório de instalação conforme o modo (AllUsers em Program Files; CurrentUser fora de Program Files/Windows)
Function AirhandCheckInstDir
  Push $1
  ReadEnvStr $1 APPDATA
  ${If} $1 != $APPDATA
    StrCpy $0 0
    !insertmacro AIRHAND_UNDER $1 $PROGRAMFILES64
    ${IfThen} $1 == 1 ${|} StrCpy $0 1 ${|}
    !insertmacro AIRHAND_UNDER $1 $PROGRAMFILES32
    ${IfThen} $1 == 1 ${|} StrCpy $0 1 ${|}
  ${Else}
    StrCpy $0 1
    !insertmacro AIRHAND_UNDER $1 $PROGRAMFILES64
    ${IfThen} $1 == 1 ${|} StrCpy $0 0 ${|}
    !insertmacro AIRHAND_UNDER $1 $PROGRAMFILES32
    ${IfThen} $1 == 1 ${|} StrCpy $0 0 ${|}
    !insertmacro AIRHAND_UNDER $1 $WINDIR
    ${IfThen} $1 == 1 ${|} StrCpy $0 0 ${|}
  ${EndIf}
  Pop $1
FunctionEnd

Function .onVerifyInstDir
  Push $0
  Call AirhandCheckInstDir
  ${If} $0 != 1
    Pop $0
    Abort
  ${EndIf}
  Pop $0
FunctionEnd

; Detecta se a bandeja do Airhand está em execução nesta sessão (evento Local\Airhand.Quit)
Function AirhandCheckRunning
  Push $0
  System::Call 'kernel32::OpenEventW(i 0x00100000, i 0, w "Local\Airhand.Quit") p .r0'
  ${If} $0 P<> 0
    StrCpy $AirhandRelaunch 1
    System::Call 'kernel32::CloseHandle(p r0)'
  ${EndIf}
  Pop $0
FunctionEnd

; Compartilha a versão do instalador via variável de ambiente para distinguir desinstalação real de atualização
Function AirhandShareVersion
  Push $0
  Push $1
  Push $2
  Push $3
  Push $4
  StrCpy $4 ""
  System::Call 'version::GetFileVersionInfoSizeW(w "$EXEPATH", p 0) i .r0'
  ${If} $0 > 0
    System::Alloc $0
    Pop $1
    System::Call 'version::GetFileVersionInfoW(w "$EXEPATH", i 0, i r0, p r1) i .r2'
    ${If} $2 <> 0
      System::Call 'version::VerQueryValueW(p r1, w "\VarFileInfo\Translation", *p .r2, *i .r3) i .r0'
      ${If} $0 <> 0
      ${AndIf} $3 >= 4
        System::Call '*$2(&i2 .r0, &i2 .r3)'
        IntFmt $0 "%04x" $0
        IntFmt $3 "%04x" $3
        System::Call 'version::VerQueryValueW(p r1, w "\StringFileInfo\$0$3\ProductVersion", *p .r2, *i .r3) i .r0'
        ${If} $0 <> 0
        ${AndIf} $3 > 0
          System::Call '*$2(&w$3 .r4)'
        ${EndIf}
      ${EndIf}
    ${EndIf}
    System::Free $1
  ${EndIf}
  ${If} $4 != ""
    System::Call 'kernel32::SetEnvironmentVariableW(w "AIRHAND_INSTALLER_VERSION", w r4)'
  ${EndIf}
  Pop $4
  Pop $3
  Pop $2
  Pop $1
  Pop $0
FunctionEnd

; Monta os argumentos extras para airhand.exe --install / --install-user com base na linha de comando
Function AirhandBuildInstallArgs
  Push $0
  StrCpy $AirhandInstallArgs ""

  ; Idioma: respeita /LANG= se informado; em instalação nova define português ("pt") por padrão
  ClearErrors
  ${GetOptions} $CMDLINE "/LANG=" $0
  ${IfNot} ${Errors}
  ${AndIf} $0 != ""
    StrCpy $AirhandInstallArgs '$AirhandInstallArgs --lang "$0"'
  ${ElseIf} $AirhandExisting == ""
    StrCpy $AirhandInstallArgs '$AirhandInstallArgs --lang pt'
  ${EndIf}

  ; Servidor customizado (/SERVER=host:porta); sem ele, usa o padrão compilado (10.172.2.181:4433)
  ClearErrors
  ${GetOptions} $CMDLINE "/SERVER=" $0
  ${IfNot} ${Errors}
  ${AndIf} $0 != ""
    StrCpy $AirhandInstallArgs '$AirhandInstallArgs --server "$0"'
  ${EndIf}

  ; Impressão digital SHA-256 do certificado (/SERVER_FP=...)
  ClearErrors
  ${GetOptions} $CMDLINE "/SERVER_FP=" $0
  ${IfNot} ${Errors}
    StrCpy $AirhandInstallArgs '$AirhandInstallArgs --server-fp "$0"'
  ${EndIf}

  ; Inicialização automática com o Windows
  ClearErrors
  ${GetOptions} $CMDLINE "/NOAUTOSTART" $0
  ${IfNot} ${Errors}
    StrCpy $AirhandInstallArgs '$AirhandInstallArgs --autostart false'
  ${Else}
    ClearErrors
    ${GetOptions} $CMDLINE "/AUTOSTART" $0
    ${IfNot} ${Errors}
      StrCpy $AirhandInstallArgs '$AirhandInstallArgs --autostart true'
    ${EndIf}
  ${EndIf}

  ; Bloqueio de tela ao encerrar sessão remota
  ClearErrors
  ${GetOptions} $CMDLINE "/NOLOCKONEND" $0
  ${IfNot} ${Errors}
    StrCpy $AirhandInstallArgs '$AirhandInstallArgs --lock-on-end false'
  ${EndIf}

  ; Terminal remoto
  ClearErrors
  ${GetOptions} $CMDLINE "/NOTERMINAL" $0
  ${IfNot} ${Errors}
    StrCpy $AirhandInstallArgs '$AirhandInstallArgs --remote-terminal false'
  ${EndIf}

  Pop $0
FunctionEnd

!ifdef AIRHAND_USBIP_VERSION
; Verifica se o computador suporta usbip-win2 (Windows 10 1903+ x64) e ainda não o possui instalado
Function AirhandUsbipMissing
  Push $1
  StrCpy $0 0
  ${If} ${IsNativeAMD64}
  ${AndIf} ${AtLeastBuild} 18362
    SetRegView 64
    ReadRegStr $1 HKLM "${AIRHAND_USBIP_UNINSTKEY}" "UninstallString"
    SetRegView 32
    ${If} $1 == ""
      ReadRegStr $1 HKLM "${AIRHAND_USBIP_UNINSTKEY}" "UninstallString"
    ${EndIf}
    SetRegView default
    ${If} $1 == ""
      StrCpy $0 1
    ${EndIf}
  ${EndIf}
  Pop $1
FunctionEnd
!endif

Function AirhandQuitBeforeInstall
  SetOutPath $TEMP
  RMDir $INSTDIR
  Quit
FunctionEnd

!macro NSIS_HOOK_PREINSTALL
  ; Limpa variáveis de ambiente destinadas apenas ao desinstalador da versão antiga
  System::Call 'kernel32::SetEnvironmentVariableW(w "AIRHAND_UPGRADE", p 0)'
  System::Call 'kernel32::SetEnvironmentVariableW(w "AIRHAND_INSTALLER_VERSION", p 0)'
  ; Instalação silenciosa (/S) não chama GUIINIT: vincula modo e valida pasta aqui
  ${If} ${Silent}
    Call AirhandBindInstall
    ${If} $AirhandExisting == "AllUsers"
    ${AndIf} $AirhandAdmin != 1
      SetErrorLevel 740 ; ERROR_ELEVATION_REQUIRED
      Call AirhandQuitBeforeInstall
    ${EndIf}
    Call AirhandCheckInstDir
    ${If} $0 != 1
      SetErrorLevel 267 ; ERROR_DIRECTORY
      Call AirhandQuitBeforeInstall
    ${EndIf}
    SetOutPath $INSTDIR
    Call AirhandCheckRunning
  ${EndIf}
  ${If} ${FileExists} "$INSTDIR\${MAINBINARYNAME}.exe"
    DetailPrint "$(AirhandDetailStopping)"
    nsExec::ExecToLog '"$INSTDIR\${MAINBINARYNAME}.exe" --stop'
    Pop $0
  ${EndIf}
  ; Encerra o motor P2P embarcado (caso esteja em execução) para permitir atualização limpa em cima da pasta existente
  nsExec::ExecToLog '"$SYSDIR\sc.exe" stop RustDesk'
  Pop $0
  nsExec::ExecToLog '"$SYSDIR\taskkill.exe" /F /IM RustDesk.exe'
  Pop $0
  Sleep 800
!macroend

!macro NSIS_HOOK_POSTINSTALL
  ; Primeira instalação: limpa registro antigo de "Desabilitado" no Gerenciador de Tarefas
  ${If} $AirhandExisting == ""
    DeleteRegValue SHCTX "${AIRHAND_STARTUPKEY}" "Airhand"
  ${EndIf}

  ; Driver de monitor virtual (MttVDD) — instalado automaticamente no modo AllUsers (sem perguntas extras),
  ; salvo se /NOVDD for passado explicitamente. Falhas não bloqueiam a instalação.
  ${If} $MultiUser.InstallMode == "AllUsers"
    ClearErrors
    ${GetOptions} $CMDLINE "/NOVDD" $1
    ${If} ${Errors}
      ReadRegStr $0 HKLM "${AIRHAND_VDDKEY}" "Instance"
      ${If} $0 != ""
        DetailPrint "$(AirhandDetailUpdatingVdd)"
      ${Else}
        DetailPrint "$(AirhandDetailInstallingVdd)"
      ${EndIf}
      WriteRegDWORD HKLM "${AIRHAND_VDDKEY}" "Asked" 1
      nsExec::ExecToLog '"$INSTDIR\${MAINBINARYNAME}.exe" --install-vdd'
      Pop $0
      ${If} $0 != 0
        DetailPrint "$(AirhandDetailVddSkipped)"
      ${EndIf}
    ${EndIf}
  ${EndIf}

  ; Driver de controles e microfone (usbip-win2) — instalado automaticamente de forma silenciosa (sem perguntas extras),
  ; salvo se /NOUSBIP for passado explicitamente.
  !ifdef AIRHAND_USBIP_VERSION
    Call AirhandUsbipMissing
    ${If} $0 == 1
      ClearErrors
      ${GetOptions} $CMDLINE "/NOUSBIP" $2
      ${If} ${Errors}
      ${AndIf} $AirhandAdmin == 1
        DetailPrint "$(AirhandDetailInstallingUsbip)"
        InitPluginsDir
        File "/oname=$PLUGINSDIR\usbip-win2-setup.exe" "${AIRHAND_USBIP_SETUP}"
        ClearErrors
        ExecWait '"$PLUGINSDIR\usbip-win2-setup.exe" /VERYSILENT /SUPPRESSMSGBOXES /NORESTART /SP- /COMPONENTS=main,client' $0
        ${If} ${Errors}
          StrCpy $0 "erro ao executar"
        ${EndIf}
        Delete "$PLUGINSDIR\usbip-win2-setup.exe"
        ${If} $0 == 0
          DetailPrint "$(AirhandDetailUsbipDone)"
        ${Else}
          DetailPrint "$(AirhandDetailUsbipFailed)"
        ${EndIf}
      ${EndIf}
    ${EndIf}
  !endif

  ; Regras automáticas do Firewall do Windows no modo AllUsers (evita bloqueios ou pop-ups de rede)
  ${If} $MultiUser.InstallMode == "AllUsers"
    ClearErrors
    ${GetOptions} $CMDLINE "/NOFIREWALL" $0
    ${If} ${Errors}
      DetailPrint "$(AirhandDetailFirewall)"
      nsExec::ExecToLog '"$SYSDIR\netsh.exe" advfirewall firewall delete rule name=all program="$INSTDIR\${MAINBINARYNAME}.exe"'
      Pop $0
      nsExec::ExecToLog '"$SYSDIR\netsh.exe" advfirewall firewall add rule name="iRemote (UDP Entrada)" dir=in action=allow program="$INSTDIR\${MAINBINARYNAME}.exe" protocol=UDP enable=yes'
      Pop $0
      nsExec::ExecToLog '"$SYSDIR\netsh.exe" advfirewall firewall add rule name="iRemote (UDP Saida)" dir=out action=allow program="$INSTDIR\${MAINBINARYNAME}.exe" protocol=UDP enable=yes'
      Pop $0
      ${If} ${FileExists} "$INSTDIR\engine\RustDesk.exe"
        nsExec::ExecToLog '"$SYSDIR\netsh.exe" advfirewall firewall delete rule name=all program="$INSTDIR\engine\RustDesk.exe"'
        Pop $0
        nsExec::ExecToLog '"$SYSDIR\netsh.exe" advfirewall firewall add rule name="iRemote P2P (Entrada)" dir=in action=allow program="$INSTDIR\engine\RustDesk.exe" enable=yes'
        Pop $0
        nsExec::ExecToLog '"$SYSDIR\netsh.exe" advfirewall firewall add rule name="iRemote P2P (Saida)" dir=out action=allow program="$INSTDIR\engine\RustDesk.exe" enable=yes'
        Pop $0
      ${EndIf}
    ${EndIf}
  ${EndIf}

  ; Instala, configura e inicia automaticamente o serviço P2P embarcado no modo AllUsers para garantir geração
  ; imediata do ID de 9 dígitos no modo Externo e permitir iniciar/parar por usuários interativos sem UAC.
  ${If} ${FileExists} "$INSTDIR\engine\RustDesk.exe"
    ${If} $MultiUser.InstallMode == "AllUsers"
      DetailPrint "$(AirhandDetailExternalService)"
      nsExec::ExecToLog '"$SYSDIR\sc.exe" query RustDesk'
      Pop $0
      ${If} $0 != 0
        nsExec::ExecToLog '"$INSTDIR\engine\RustDesk.exe" --install-service'
        Pop $0
        Sleep 800
      ${EndIf}
      nsExec::ExecToLog '"$SYSDIR\sc.exe" config RustDesk start= auto'
      Pop $0
      nsExec::ExecToLog '"$SYSDIR\sc.exe" sdset RustDesk D:(A;;CCLCSWRPWPDTLOCRRC;;;SY)(A;;CCDCLCSWRPWPDTLOCRSDRCWDWO;;;BA)(A;;CCLCSWRPWPLOCRRC;;;IU)(A;;CCLCSWLOCRRC;;;SU)'
      Pop $0
      nsExec::ExecToLog '"$SYSDIR\sc.exe" start RustDesk'
      Pop $0
      ${If} $0 != 0
      ${AndIf} $0 != 1056
        ; Se o serviço pré-existente apontava para um caminho quebrado/removido, reconfigura para o motor embarcado e inicia novamente.
        nsExec::ExecToLog '"$SYSDIR\sc.exe" config RustDesk binPath= "\"$INSTDIR\engine\RustDesk.exe\" --service" start= auto'
        Pop $0
        nsExec::ExecToLog '"$SYSDIR\sc.exe" start RustDesk'
        Pop $0
      ${EndIf}
      Sleep 1000
      nsExec::ExecToLog '"$INSTDIR\engine\RustDesk.exe" --get-id'
      Pop $0
    ${EndIf}
  ${EndIf}

  ; Habilita SoftwareSASGeneration para permitir envio remoto de Ctrl+Alt+Del (SendSAS) no serviço AllUsers
  ${If} $MultiUser.InstallMode == "AllUsers"
    ReadRegDWORD $0 HKLM "SOFTWARE\Microsoft\Windows\CurrentVersion\Policies\System" "SoftwareSASGeneration"
    ${If} $0 == ""
    ${OrIf} $0 == 0
      WriteRegDWORD HKLM "SOFTWARE\Microsoft\Windows\CurrentVersion\Policies\System" "SoftwareSASGeneration" 3
    ${ElseIf} $0 == 2
      WriteRegDWORD HKLM "SOFTWARE\Microsoft\Windows\CurrentVersion\Policies\System" "SoftwareSASGeneration" 3
    ${EndIf}
  ${EndIf}

  ; Registra o serviço ou a instalação do usuário aplicando idioma/servidor/opções em config.toml
  Call AirhandBuildInstallArgs
  ${If} $MultiUser.InstallMode == "CurrentUser"
    DetailPrint "$(AirhandDetailInstallUser)"
    nsExec::ExecToLog '"$INSTDIR\${MAINBINARYNAME}.exe" --install-user$AirhandInstallArgs'
    Pop $0
    ${If} $0 != 0
      MessageBox MB_ICONEXCLAMATION "$(AirhandUserFailed)" /SD IDOK
    ${EndIf}
  ${Else}
    DetailPrint "$(AirhandDetailInstallService)"
    nsExec::ExecToLog '"$INSTDIR\${MAINBINARYNAME}.exe" --install$AirhandInstallArgs'
    Pop $0
    ${If} $0 != 0
      MessageBox MB_ICONEXCLAMATION "$(AirhandServiceFailed)" /SD IDOK
    ${EndIf}
  ${EndIf}

  ; Se a bandeja estava aberta antes da atualização, reabre com a conta do usuário logado
  ${If} $AirhandRelaunch = 1
    nsis_tauri_utils::RunAsUser "$INSTDIR\${MAINBINARYNAME}.exe" ""
  ${EndIf}
!macroend

; ───────────────────────────── Desinstalador ─────────────────────────────

Var AirhandRemoveVdd
Var AirhandVddCheckbox
UninstPage custom un.AirhandVddPage un.AirhandVddPageLeave

Function un.AirhandVddPage
  StrCpy $AirhandRemoveVdd 0
  ${If} ${Silent}
    Abort
  ${EndIf}
  Push $0
  ClearErrors
  ${GetOptions} $CMDLINE "/P" $0
  ${IfNot} ${Errors}
    Pop $0
    Abort
  ${EndIf}
  ClearErrors
  ${GetOptions} $CMDLINE "/UPDATE" $0
  ${IfNot} ${Errors}
    Pop $0
    Abort
  ${EndIf}
  ReadEnvStr $0 AIRHAND_UPGRADE
  ${If} $0 == "1"
    Pop $0
    Abort
  ${EndIf}
  ReadRegStr $0 HKLM "${AIRHAND_VDDKEY}" "Instance"
  ${If} $0 == ""
    Pop $0
    Abort
  ${EndIf}
  Pop $0
  !insertmacro MUI_HEADER_TEXT "$(AirhandVddPageTitle)" "$(AirhandVddPageSubtitle)"
  nsDialogs::Create 1018
  Pop $0
  ${NSD_CreateLabel} 0 0 100% 60u "$(AirhandVddPageText)"
  Pop $0
  ${NSD_CreateCheckbox} 0 68u 100% 12u "$(AirhandVddRemove)"
  Pop $AirhandVddCheckbox
  nsDialogs::Show
FunctionEnd

Function un.AirhandVddPageLeave
  ${NSD_GetState} $AirhandVddCheckbox $AirhandRemoveVdd
FunctionEnd

!define MUI_CUSTOMFUNCTION_UNGUIINIT un.AirhandGuiInit
Function un.AirhandGuiInit
  Call un.AirhandBindUninstall
  ${If} $AirhandExisting == "AllUsers"
  ${AndIf} $AirhandAdmin != 1
    ClearErrors
    ExecShell "runas" "$INSTDIR\uninstall.exe"
    ${If} ${Errors}
      MessageBox MB_ICONEXCLAMATION "$(AirhandUninstallNeedsAdmin)"
    ${EndIf}
    Quit
  ${EndIf}
FunctionEnd

Function un.AirhandBindUninstall
  Push $0
  Call un.AirhandCheckAdmin
  StrCpy $AirhandExisting ""
  ReadRegStr $0 HKLM "${AIRHAND_UNINSTKEY}" "InstallLocation"
  ${If} $0 == '"$INSTDIR"'
    StrCpy $AirhandExisting "AllUsers"
    ${If} $AirhandAdmin == 1
      Call un.MultiUser.InstallMode.AllUsers
    ${EndIf}
  ${Else}
    ReadRegStr $0 HKCU "${AIRHAND_UNINSTKEY}" "InstallLocation"
    ${If} $0 == '"$INSTDIR"'
      StrCpy $AirhandExisting "CurrentUser"
      Call un.MultiUser.InstallMode.CurrentUser
    ${EndIf}
  ${EndIf}
  Pop $0
FunctionEnd

!macro NSIS_HOOK_PREUNINSTALL
  Call un.AirhandBindUninstall
  ${If} $AirhandExisting == "AllUsers"
  ${AndIf} $AirhandAdmin != 1
    SetErrorLevel 740 ; ERROR_ELEVATION_REQUIRED
    Quit
  ${EndIf}
  DetailPrint "$(AirhandDetailRemoving)"
  nsExec::ExecToLog '"$SYSDIR\sc.exe" stop RustDesk'
  Pop $0
  nsExec::ExecToLog '"$SYSDIR\taskkill.exe" /F /IM RustDesk.exe'
  Pop $0
  nsExec::ExecToLog '"$INSTDIR\${MAINBINARYNAME}.exe" --uninstall'
  Pop $0
  ${If} $0 != 0
    ${If} $MultiUser.InstallMode == "AllUsers"
      nsExec::ExecToLog '"$SYSDIR\sc.exe" stop Airhand'
      Pop $0
      Sleep 3000
      nsExec::ExecToLog '"$SYSDIR\sc.exe" delete Airhand'
      Pop $0
      DeleteRegValue HKLM "${AIRHAND_RUNKEY}" "Airhand"
    ${Else}
      DeleteRegValue HKCU "${AIRHAND_RUNKEY}" "Airhand"
      DeleteRegValue HKCU "${AIRHAND_USERKEY}" "UserInstall"
    ${EndIf}
  ${EndIf}
  ${If} $AirhandRemoveVdd == ${BST_CHECKED}
    DetailPrint "$(AirhandDetailRemovingVdd)"
    nsExec::ExecToLog '"$INSTDIR\${MAINBINARYNAME}.exe" --uninstall-vdd'
    Pop $0
  ${EndIf}
!macroend

!macro NSIS_HOOK_POSTUNINSTALL
  ReadEnvStr $0 AIRHAND_UPGRADE
  ReadEnvStr $1 AIRHAND_INSTALLER_VERSION
  ${If} $1 == "${VERSION}"
    StrCpy $0 ""
  ${EndIf}
  ${If} $UpdateMode <> 1
  ${AndIf} $0 != "1"
    Delete "$INSTDIR\config.toml"
    Delete "$INSTDIR\config.toml.tmp"
    Delete "$INSTDIR\config.toml.*.tmp"
    RMDir "$INSTDIR"
    DeleteRegKey SHCTX "${MANUPRODUCTKEY}"
    DeleteRegKey /ifempty SHCTX "${MANUKEY}"
    DeleteRegValue HKCU "${MANUPRODUCTKEY}" "Installer Language"
    DeleteRegKey /ifempty HKCU "${MANUPRODUCTKEY}"
    DeleteRegKey /ifempty HKCU "${MANUKEY}"
    DeleteRegKey /ifempty HKCU "${AIRHAND_USERKEY}"
    DeleteRegKey HKCU "Software\iRemote"
    DeleteRegValue SHCTX "${AIRHAND_STARTUPKEY}" "Airhand"
    ReadRegStr $2 HKLM "${AIRHAND_VDDKEY}" "Instance"
    ${If} $2 == ""
      DeleteRegKey HKLM "${AIRHAND_VDDKEY}"
    ${EndIf}
    DeleteRegKey /ifempty HKLM "${MANUKEY}"
    SetShellVarContext current
    RMDir /r "$APPDATA\${BUNDLEID}"
    RMDir /r "$LOCALAPPDATA\${BUNDLEID}"
    nsExec::ExecToLog '"$SYSDIR\netsh.exe" advfirewall firewall delete rule name=all program="$INSTDIR\${MAINBINARYNAME}.exe"'
    Pop $0
    nsExec::ExecToLog '"$SYSDIR\netsh.exe" advfirewall firewall delete rule name=all program="$INSTDIR\engine\RustDesk.exe"'
    Pop $0
    RMDir /r "$INSTDIR\engine"
    RMDir "$INSTDIR"
  ${EndIf}
  FindFirst $1 $2 "$TEMP\airhand-webview-*"
  ${DoWhile} $2 != ""
    RMDir /r "$TEMP\$2"
    FindNext $1 $2
  ${Loop}
  FindClose $1
!macroend
