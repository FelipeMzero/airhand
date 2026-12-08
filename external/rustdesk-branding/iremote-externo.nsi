; Instalador NSIS (PT-BR) do iRemote Externo (baseado no RustDesk — sem servidor próprio)
; Empacota o cliente Windows x64 do RustDesk com identidade institucional HRMJ / ISMS,
; atalhos na Área de Trabalho e Menu Iniciar e configuração padrão PT-BR (rede pública P2P).

!include "MUI2.nsh"

!ifndef APP_VERSION
  !define APP_VERSION "0.4.3"
!endif
!ifndef SOURCE_EXE
  !define SOURCE_EXE "rustdesk-portable.exe"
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
!define MUI_WELCOMEPAGE_TEXT "Este assistente instalará o iRemote Externo (baseado no RustDesk) para suporte remoto externo sem necessidade de servidor próprio.$\r$\n$\r$\n• Funciona via internet / P2P (rede pública RustDesk)$\r$\n• Integrado ao botão 'Acesso Externo' do iRemote Local$\r$\n• Idioma padrão: Português (Brasil)$\r$\n$\r$\nClique em Próximo para continuar."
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

  ; Encerra instância anterior caso esteja rodando (atualização OTA / reinstalação)
  nsExec::ExecToLog 'taskkill /F /IM iRemoteExterno.exe'
  Sleep 400

  File "/oname=iRemoteExterno.exe" "${SOURCE_EXE}"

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

  ; Atalhos
  CreateDirectory "$SMPROGRAMS\iRemote Externo"
  CreateShortcut "$SMPROGRAMS\iRemote Externo\iRemote Externo.lnk" "$INSTDIR\iRemoteExterno.exe"
  CreateShortcut "$SMPROGRAMS\iRemote Externo\Desinstalar iRemote Externo.lnk" "$INSTDIR\Uninstall.exe"
  CreateShortcut "$DESKTOP\iRemote Externo.lnk" "$INSTDIR\iRemoteExterno.exe"

  WriteUninstaller "$INSTDIR\Uninstall.exe"
SectionEnd

Section "Uninstall"
  nsExec::ExecToLog 'taskkill /F /IM iRemoteExterno.exe'
  Sleep 400
  nsExec::ExecToLog 'netsh advfirewall firewall delete rule name="iRemote Externo"'
  Delete "$DESKTOP\iRemote Externo.lnk"
  RMDir /r "$SMPROGRAMS\iRemote Externo"
  Delete "$INSTDIR\iRemoteExterno.exe"
  Delete "$INSTDIR\Uninstall.exe"
  RMDir "$INSTDIR"
  DeleteRegKey HKLM "Software\Microsoft\Windows\CurrentVersion\Uninstall\iRemoteExterno"
  DeleteRegKey HKLM "Software\iRemoteExterno"
SectionEnd
