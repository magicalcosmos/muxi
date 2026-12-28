Unicode true
!include "MUI2.nsh"
!include "LogicLib.nsh"
!include "x64.nsh"

!define PRODUCT_NAME "Muxi"
!define PRODUCT_VERSION "0.1.0"
!define PRODUCT_PUBLISHER "Muxi"
!define PRODUCT_EXE "muxi-desktop.exe"
!define APP_EXE "..\target\release\muxi-desktop.exe"
!define INSTALL_DIR "$LOCALAPPDATA\Programs\Muxi"
!define UNINST_KEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\Muxi"
!define WEBVIEW2_GUID "{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}"
!define WEBVIEW2_URL "https://go.microsoft.com/fwlink/p/?LinkId=2124703"

Name "${PRODUCT_NAME} ${PRODUCT_VERSION}"
OutFile "..\..\..\release\Muxi-Setup-${PRODUCT_VERSION}.exe"
InstallDir "${INSTALL_DIR}"
InstallDirRegKey HKCU "Software\Muxi" "InstallDir"
RequestExecutionLevel user
SetCompressor /SOLID lzma
SetCompressorDictSize 32
BrandingText "Muxi"

VIProductVersion "${PRODUCT_VERSION}.0"
VIAddVersionKey /LANG=2052 "ProductName" "${PRODUCT_NAME}"
VIAddVersionKey /LANG=2052 "FileDescription" "Muxi 安装程序"
VIAddVersionKey /LANG=2052 "FileVersion" "${PRODUCT_VERSION}"
VIAddVersionKey /LANG=2052 "ProductVersion" "${PRODUCT_VERSION}"
VIAddVersionKey /LANG=2052 "LegalCopyright" "Copyright (C) 2026 Muxi"

!define MUI_ABORTWARNING
!define MUI_ICON "..\icons\icon.ico"
!define MUI_UNICON "..\icons\icon.ico"
!define MUI_WELCOMEPAGE_TITLE "欢迎安装 Muxi"
!define MUI_WELCOMEPAGE_TEXT "Muxi 是一个本地优先的桌面 AI 编程工作区。$\r$\n$\r$\n安装程序会将 Muxi 安装到当前用户目录，不需要管理员权限。$\r$\n$\r$\n点击“下一步”继续。"
!define MUI_DIRECTORYPAGE_TEXT_TOP "Muxi 将安装到以下文件夹。点击“下一步”开始安装。"
!define MUI_DIRECTORYPAGE_TEXT_DESTINATION "安装文件夹"
!define MUI_FINISHPAGE_TITLE "Muxi 安装完成"
!define MUI_FINISHPAGE_TEXT "Muxi 已安装完成，可以从开始菜单或桌面快捷方式启动。"
!define MUI_FINISHPAGE_RUN "$INSTDIR\${PRODUCT_EXE}"
!define MUI_FINISHPAGE_RUN_TEXT "运行 Muxi"
!define MUI_UNCONFIRMPAGE_TEXT_TOP "将从本机卸载 Muxi。你的项目文件、配置和聊天记录不会被删除。"
!define MUI_UNCONFIRMPAGE_TEXT_LOCATION "卸载程序"

!insertmacro MUI_PAGE_WELCOME
!insertmacro MUI_PAGE_DIRECTORY
!insertmacro MUI_PAGE_INSTFILES
!insertmacro MUI_PAGE_FINISH

!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES

!insertmacro MUI_LANGUAGE "SimpChinese"

Function .onInit
  SetShellVarContext current
  nsExec::ExecToStack 'cmd /c tasklist /FI "IMAGENAME eq ${PRODUCT_EXE}" /NH | find /I "${PRODUCT_EXE}"'
  Pop $0
  Pop $1
  ${If} $0 == 0
    IfSilent close_running
    MessageBox MB_YESNO|MB_ICONQUESTION "Muxi 正在运行。是否关闭 Muxi 并继续安装？" IDYES close_running IDNO cancel_install
    cancel_install:
      Abort
    close_running:
      nsExec::Exec 'cmd /c taskkill /IM ${PRODUCT_EXE} /F >nul 2>&1'
      Sleep 600
  ${EndIf}
FunctionEnd

Function un.onInit
  nsExec::ExecToStack 'cmd /c tasklist /FI "IMAGENAME eq ${PRODUCT_EXE}" /NH | find /I "${PRODUCT_EXE}"'
  Pop $0
  Pop $1
  ${If} $0 == 0
    IfSilent un_close_running
    MessageBox MB_YESNO|MB_ICONQUESTION "Muxi 正在运行。是否关闭 Muxi 并继续卸载？" IDYES un_close_running IDNO un_cancel
    un_cancel:
      Abort
    un_close_running:
      nsExec::Exec 'cmd /c taskkill /IM ${PRODUCT_EXE} /F >nul 2>&1'
      Sleep 600
  ${EndIf}
FunctionEnd

Section "-WebView2"
  ReadRegStr $0 HKLM "SOFTWARE\Microsoft\EdgeUpdate\Clients\${WEBVIEW2_GUID}" "pv"
  ${If} $0 == ""
    ReadRegStr $0 HKCU "SOFTWARE\Microsoft\EdgeUpdate\Clients\${WEBVIEW2_GUID}" "pv"
  ${EndIf}

  ${If} $0 == ""
    webview2_retry:
      DetailPrint "正在下载 Microsoft Edge WebView2 Runtime..."
      Delete "$TEMP\MicrosoftEdgeWebview2Setup.exe"
      NSISdl::download "${WEBVIEW2_URL}" "$TEMP\MicrosoftEdgeWebview2Setup.exe"
      Pop $0
      ${If} $0 != "success"
        MessageBox MB_ICONSTOP|MB_ABORTRETRYIGNORE "无法下载 WebView2 Runtime。$\r$\n$\r$\n请检查网络连接后重试，或手动安装：$\r$\n${WEBVIEW2_URL}" IDRETRY webview2_retry IDIGNORE webview2_done
        Abort
      ${EndIf}

      DetailPrint "正在安装 Microsoft Edge WebView2 Runtime..."
      ExecWait '"$TEMP\MicrosoftEdgeWebview2Setup.exe" /silent /install' $1
      Delete "$TEMP\MicrosoftEdgeWebview2Setup.exe"
      ${If} $1 != 0
        MessageBox MB_ICONSTOP|MB_ABORTRETRYIGNORE "WebView2 Runtime 安装失败（错误码 $1）。$\r$\n$\r$\n请重试，或手动安装：$\r$\n${WEBVIEW2_URL}" IDRETRY webview2_retry IDIGNORE webview2_done
        Abort
      ${EndIf}
    webview2_done:
  ${EndIf}
SectionEnd

Section "Muxi" SecMain
  SetOutPath "$INSTDIR"
  SetOverwrite on
  File "${APP_EXE}"
  WriteUninstaller "$INSTDIR\uninstall.exe"

  CreateDirectory "$SMPROGRAMS\Muxi"
  CreateShortcut "$SMPROGRAMS\Muxi\Muxi.lnk" "$INSTDIR\${PRODUCT_EXE}"
  CreateShortcut "$DESKTOP\Muxi.lnk" "$INSTDIR\${PRODUCT_EXE}"

  WriteRegStr HKCU "Software\Muxi" "InstallDir" "$INSTDIR"
  WriteRegStr HKCU "${UNINST_KEY}" "DisplayName" "${PRODUCT_NAME}"
  WriteRegStr HKCU "${UNINST_KEY}" "DisplayVersion" "${PRODUCT_VERSION}"
  WriteRegStr HKCU "${UNINST_KEY}" "Publisher" "${PRODUCT_PUBLISHER}"
  WriteRegStr HKCU "${UNINST_KEY}" "DisplayIcon" "$INSTDIR\${PRODUCT_EXE},0"
  WriteRegStr HKCU "${UNINST_KEY}" "InstallLocation" "$INSTDIR"
  WriteRegStr HKCU "${UNINST_KEY}" "UninstallString" "$\"$INSTDIR\uninstall.exe$\""
  WriteRegStr HKCU "${UNINST_KEY}" "QuietUninstallString" "$\"$INSTDIR\uninstall.exe$\" /S"
  WriteRegDWORD HKCU "${UNINST_KEY}" "NoModify" 1
  WriteRegDWORD HKCU "${UNINST_KEY}" "NoRepair" 1
SectionEnd

Section "Uninstall"
  SetShellVarContext current
  Delete "$DESKTOP\Muxi.lnk"
  Delete "$SMPROGRAMS\Muxi\Muxi.lnk"
  RMDir "$SMPROGRAMS\Muxi"

  Delete "$INSTDIR\${PRODUCT_EXE}"
  Delete "$INSTDIR\uninstall.exe"
  RMDir "$INSTDIR"

  DeleteRegKey HKCU "${UNINST_KEY}"
  DeleteRegKey HKCU "Software\Muxi"
SectionEnd
