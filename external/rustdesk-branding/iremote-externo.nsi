; Instalador NSIS (PT-BR) do iRemote Externo (HRMJ / ISMS)
; Empacota o aplicativo iRemote (edição external — interface iRemote + logos HRMJ/ISMS +
; conexão em 3 modos + cadastro pós-instalação de senhas de acesso remoto em Configurações + OTA)
; junto com o motor embarcado do RustDesk (Rust/librustdesk.dll) em $INSTDIR\engine\.

!include "MUI2.nsh"

!ifndef APP_VERSION
  !define APP_VERSION "0.4.4"
!endif
!ifndef APP_EXE
  !define APP_EXE "iRemoteExterno.exe"
!endif
!ifndef ENGINE_DIR
  !define ENGINE_DIR "engine"
!endif
!ifndef OUT_FILE
  !define OUT_FILE "iRemote-Externo_${APP_VERSION}_x64-setup.exe"
!endif

Name "iRemote Externo ${APP_VERSION} (HRMJ / ISMS)"
OutFile "${OUT_FILE}"
InstallDir "$PROGRAMFILES64\iRemote Externo"
InstallDirRegKey HKLM "Software\iRemoteExterno" "InstallDir"
RequestExecutionLevel admin
Unicode True
SetCompressor /SOLID lzma

!define MUI_ABORTWARNING
!define MUI_WELCOMEPAGE_TITLE "Instalador do iRemote Externo (HRMJ / ISMS)"
!define MUI_WELCOMEPAGE_TEXT "Este assistente instalará o iRemote Externo com o mesmo método de conexão do iRemote Local e motor P2P RustDesk embarcado (sem necessidade de servidor próprio).$\r$\n$\r$\n• Funciona via internet (rede pública P2P — zero servidor)$\r$\n• Cadastre a senha de acesso remoto após a instalação em Configurações → Este dispositivo$\r$\n• Atualização automática OTA via GitHub Releases$\r$\n$\r$\nClique em Próximo para continuar."
!define MUI_FINISHPAGE_RUN "$INSTDIR\iRemoteExterno.exe"
!define MUI_FINISHPAGE_RUN_TEXT "Abrir iRemote Externo agora"

!insertmacro MUI_PAGE_WELCOME
!insertmacro MUI_PAGE_DIRECTORY
!insertmacro MUI_PAGE_INSTFILES
!insertmacro MUI_PAGE_FINISH

!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES

!insertmacro MUI_LANGUAGE "PortugueseBR"

Section "iRemote Externo" SecMain
  SetOutPath "$INSTDIR"

  ; Encerra instâncias anteriores caso esteja atualizando (OTA ou reinstalação)
  nsExec::ExecToLog 'taskkill /F /IM iRemoteExterno.exe'
  nsExec::ExecToLog 'sc stop RustDesk'
  nsExec::ExecToLog 'taskkill /F /IM RustDesk.exe'
  Sleep 500

  ; Binário principal do iRemote Externo (Tauri + React + Rust, IREMOTE_EDITION=external)
  File "/oname=iRemoteExterno.exe" "${APP_EXE}"

  ; Motor RustDesk embarcado (RustDesk.exe + librustdesk.dll + runtime mínimo) em $INSTDIR\engine
  SetOutPath "$INSTDIR\engine"
  File /r "${ENGINE_DIR}\*.*"

  SetOutPath "$INSTDIR"

  ; Instala e inicia o serviço Windows do motor externo em segundo plano (acesso não supervisionado / UAC)
  nsExec::ExecToLog '"$INSTDIR\engine\RustDesk.exe" --install-service'
  nsExec::ExecToLog 'sc start RustDesk'

  ; Registra instalação no Windows e em Programas e Recursos
  WriteRegStr HKLM "Software\iRemoteExterno" "InstallDir" "$INSTDIR"
  WriteRegStr HKLM "Software\iRemoteExterno" "Version" "${APP_VERSION}"
  WriteRegStr HKLM "Software\Microsoft\Windows\CurrentVersion\Uninstall\iRemoteExterno" "DisplayName" "iRemote Externo (HRMJ / ISMS)"
  WriteRegStr HKLM "Software\Microsoft\Windows\CurrentVersion\Uninstall\iRemoteExterno" "DisplayVersion" "${APP_VERSION}"
  WriteRegStr HKLM "Software\Microsoft\Windows\CurrentVersion\Uninstall\iRemoteExterno" "Publisher" "HRMJ / Instituto Mais Saúde"
  WriteRegStr HKLM "Software\Microsoft\Windows\CurrentVersion\Uninstall\iRemoteExterno" "UninstallString" '"$INSTDIR\Uninstall.exe"'
  WriteRegStr HKLM "Software\Microsoft\Windows\CurrentVersion\Uninstall\iRemoteExterno" "DisplayIcon" "$INSTDIR\iRemoteExterno.exe"
  WriteRegDWORD HKLM "Software\Microsoft\Windows\CurrentVersion\Uninstall\iRemoteExterno" "NoModify" 1
  WriteRegDWORD HKLM "Software\Microsoft\Windows\CurrentVersion\Uninstall\iRemoteExterno" "NoRepair" 1

  ; Regras no Firewall do Windows
  nsExec::ExecToLog 'netsh advfirewall firewall delete rule name="iRemote Externo"'
  nsExec::ExecToLog 'netsh advfirewall firewall add rule name="iRemote Externo" dir=in action=allow program="$INSTDIR\iRemoteExterno.exe" enable=yes'
  nsExec::ExecToLog 'netsh advfirewall firewall delete rule name="iRemote Externo Engine"'
  nsExec::ExecToLog 'netsh advfirewall firewall add rule name="iRemote Externo Engine" dir=in action=allow program="$INSTDIR\engine\RustDesk.exe" enable=yes'

  ; Atalhos apenas para o iRemote Externo (sem poluir com atalhos separados do RustDesk)
  CreateDirectory "$SMPROGRAMS\iRemote Externo"
  CreateShortcut "$SMPROGRAMS\iRemote Externo\iRemote Externo.lnk" "$INSTDIR\iRemoteExterno.exe"
  CreateShortcut "$SMPROGRAMS\iRemote Externo\Desinstalar iRemote Externo.lnk" "$INSTDIR\Uninstall.exe"
  CreateShortcut "$DESKTOP\iRemote Externo.lnk" "$INSTDIR\iRemoteExterno.exe"

  WriteUninstaller "$INSTDIR\Uninstall.exe"

  ; Se foi executado em modo silencioso/OTA (/S), reabre automaticamente o iRemote Externo atualizado
  IfSilent 0 +2
    Exec '"$INSTDIR\iRemoteExterno.exe"'
SectionEnd

Section "Uninstall"
  nsExec::ExecToLog 'taskkill /F /IM iRemoteExterno.exe'
  nsExec::ExecToLog '"$INSTDIR\engine\RustDesk.exe" --uninstall-service'
  nsExec::ExecToLog 'sc stop RustDesk'
  nsExec::ExecToLog 'taskkill /F /IM RustDesk.exe'
  Sleep 500
  nsExec::ExecToLog 'netsh advfirewall firewall delete rule name="iRemote Externo"'
  nsExec::ExecToLog 'netsh advfirewall firewall delete rule name="iRemote Externo Engine"'
  Delete "$DESKTOP\iRemote Externo.lnk"
  RMDir /r "$SMPROGRAMS\iRemote Externo"
  RMDir /r "$INSTDIR\engine"
  Delete "$INSTDIR\iRemoteExterno.exe"
  Delete "$INSTDIR\Uninstall.exe"
  RMDir "$INSTDIR"
  DeleteRegKey HKLM "Software\Microsoft\Windows\CurrentVersion\Uninstall\iRemoteExterno"
  DeleteRegKey HKLM "Software\iRemoteExterno"
SectionEnd
