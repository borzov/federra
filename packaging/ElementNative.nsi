Unicode true
RequestExecutionLevel user
!include "WordFunc.nsh"
!include "x64.nsh"
!include "Win\COM.nsh"
!include "Win\Propkey.nsh"
!define APP "Federra"
!define APP_ID "org.example.ElementNative"
!define IDENTITY "Software\Classes\AppUserModelId\${APP_ID}"
!define UNINSTALL "Software\Microsoft\Windows\CurrentVersion\Uninstall\ElementNative"
!define CAP "Software\ElementNative\Capabilities"
!define CLASS "Software\Classes\ElementNative.Matrix"
Name "${APP}"
Icon "ElementNative.ico"
OutFile "${OUTPUT}"
InstallDir "$LOCALAPPDATA\Programs\Federra"
VIProductVersion "${VERSION}.0"
VIAddVersionKey "ProductName" "${APP}"
VIAddVersionKey "FileDescription" "${APP} Installer"
VIAddVersionKey "FileVersion" "${VERSION}"
VIAddVersionKey "LegalCopyright" "Federra contributors"
Page instfiles
UninstPage uninstConfirm
UninstPage instfiles

Function .onInit
  ${IfNot} ${RunningX64}
    MessageBox MB_ICONSTOP "64-bit Windows required." /SD IDOK
    Abort
  ${EndIf}
  SetRegView 64
  ReadRegStr $0 HKCU "${UNINSTALL}" "DisplayVersion"
  ${VersionCompare} "$0" "${VERSION}" $1
  StrCmp $1 1 0 +3
    MessageBox MB_ICONSTOP "A newer version is installed." /SD IDOK
    Abort
FunctionEnd

Section "Install"
  SetRegView 64
  SetShellVarContext current
  SetOutPath "$INSTDIR"
  File /oname=FederraAuth.exe "${AUTH}"
  File /oname=federra.new "${BINARY}"
  File /oname=ElementNative.ico "ElementNative.ico"
  File /oname=LUCIDE-LICENSE.txt "..\prototype\LUCIDE-LICENSE"
  ClearErrors
  IfFileExists "$INSTDIR\federra.exe" 0 move
  Rename "$INSTDIR\federra.exe" "$INSTDIR\federra.old"
  IfErrors locked
move:
  Rename "$INSTDIR\federra.new" "$INSTDIR\federra.exe"
  IfErrors rollback
  WriteUninstaller "$INSTDIR\Uninstall.exe"
  Delete "$INSTDIR\federra.old"
  CreateShortcut "$SMPROGRAMS\Federra.lnk" "$INSTDIR\federra.exe" "" "$INSTDIR\ElementNative.ico"
  WriteRegStr HKCU "${IDENTITY}" "DisplayName" "${APP}"
  ; GPS_READWRITE. Match the Start shortcut to the process and toast notifier.
  System::Call 'shell32::SHGetPropertyStoreFromParsingName(w "$SMPROGRAMS\Federra.lnk", p 0, i 2, g "${IID_IPropertyStore}", *p .r0) i.r1'
  ${If} $1 = 0
    System::Call '*${SYSSTRUCT_PROPERTYKEY}(${PKEY_AppUserModel_ID})p.r2'
    System::Call '*(&w${NSIS_MAX_STRLEN} "${APP_ID}")p.r4'
    System::Call '*${SYSSTRUCT_PROPVARIANT}(${VT_LPWSTR},,p r4)p.r3'
    ${IPropertyStore::SetValue} $0 '($2,$3).r1'
    ${If} $1 = 0
      ${IPropertyStore::Commit} $0 '().r1'
    ${EndIf}
    System::Free $3
    System::Free $4
    System::Free $2
    ${IUnknown::Release} $0 ""
  ${EndIf}
  ${If} $1 != 0
    DetailPrint "Could not register the notification shortcut ($1)"
  ${EndIf}
  WriteRegStr HKCU "${UNINSTALL}" "DisplayName" "${APP}"
  WriteRegStr HKCU "${UNINSTALL}" "DisplayVersion" "${VERSION}"
  WriteRegStr HKCU "${UNINSTALL}" "DisplayIcon" "$INSTDIR\ElementNative.ico"
  WriteRegStr HKCU "${UNINSTALL}" "UninstallString" '"$INSTDIR\Uninstall.exe"'
  WriteRegDWORD HKCU "${UNINSTALL}" "NoModify" 1
  WriteRegDWORD HKCU "${UNINSTALL}" "NoRepair" 1
  ; Offer the handler in Default Apps without replacing the user's choice.
  WriteRegStr HKCU "${CLASS}" "" "URL:Matrix"
  WriteRegStr HKCU "${CLASS}" "URL Protocol" ""
  WriteRegStr HKCU "${CLASS}\shell\open\command" "" '"$INSTDIR\federra.exe" "%1"'
  WriteRegStr HKCU "${CAP}" "ApplicationName" "${APP}"
  WriteRegStr HKCU "${CAP}" "ApplicationDescription" "Matrix messenger"
  WriteRegStr HKCU "${CAP}\URLAssociations" "matrix" "ElementNative.Matrix"
  WriteRegStr HKCU "Software\RegisteredApplications" "${APP}" "${CAP}"
  Goto done
rollback:
  Rename "$INSTDIR\federra.old" "$INSTDIR\federra.exe"
locked:
  Delete "$INSTDIR\federra.new"
  MessageBox MB_ICONSTOP "Close Federra and try again." /SD IDOK
  Abort
done:
SectionEnd

Section "Uninstall"
  SetRegView 64
  SetShellVarContext current
  ClearErrors
  Delete "$INSTDIR\FederraAuth.exe"
  Delete "$INSTDIR\federra.exe"
  IfErrors 0 +3
    MessageBox MB_ICONSTOP "Close Federra and try again." /SD IDOK
    Abort
  Delete "$SMPROGRAMS\Federra.lnk"
  Delete "$INSTDIR\ElementNative.ico"
  Delete "$INSTDIR\LUCIDE-LICENSE.txt"
  Delete "$INSTDIR\Uninstall.exe"
  RMDir "$INSTDIR"
  DeleteRegKey HKCU "${UNINSTALL}"
  DeleteRegKey HKCU "${CLASS}"
  DeleteRegKey HKCU "${CAP}"
  DeleteRegKey /ifempty HKCU "Software\ElementNative"
  DeleteRegValue HKCU "Software\RegisteredApplications" "${APP}"
  DeleteRegKey HKCU "${IDENTITY}"
SectionEnd
