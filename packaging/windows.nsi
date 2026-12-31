!include "MUI2.nsh"
!include "x64.nsh"

!define ID "io.github.BulatRuslanovich.LolyMC"
!define KEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\${ID}"
!define BIN "lolymc-desktop.exe"
!define ROOT "$LOCALAPPDATA\Programs\LolyMC"

Unicode true
RequestExecutionLevel user
Name "LolyMC @VERSION@"
OutFile "LolyMC-Installer.exe"
InstallDir "${ROOT}"
SetCompressor /SOLID lzma
SetDateSave off
CRCCheck force
VIProductVersion "@VERSION_NUM@.0"
VIAddVersionKey "ProductName" "LolyMC"
VIAddVersionKey "CompanyName" "LolyMC contributors"
VIAddVersionKey "ProductVersion" "@VERSION@"
VIAddVersionKey "FileVersion" "@VERSION@"
VIAddVersionKey "FileDescription" "LolyMC Setup"
VIAddVersionKey "LegalCopyright" "LolyMC contributors"
!define MUI_ICON "lolymc.ico"
!define MUI_UNICON "lolymc.ico"
!define MUI_WELCOMEPAGE_TEXT "$(Welcome)"
!insertmacro MUI_PAGE_WELCOME
!insertmacro MUI_PAGE_INSTFILES
!insertmacro MUI_PAGE_FINISH
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_LANGUAGE "English"
!insertmacro MUI_LANGUAGE "Russian"

LangString Welcome ${LANG_ENGLISH} "LolyMC will be installed for this user in:$\r$\n$INSTDIR$\r$\n$\r$\nClose LolyMC before updating. Your settings and instances will stay in their existing locations.$\r$\n$\r$\nNot an official Minecraft product. Not approved by or associated with Mojang or Microsoft."
LangString Welcome ${LANG_RUSSIAN} "LolyMC будет установлен для текущего пользователя в папку$\r$\n$INSTDIR$\r$\n$\r$\nПеред обновлением закройте LolyMC. Ваши настройки и сборки останутся на месте.$\r$\n$\r$\nНезависимый проект. Mojang и Microsoft не участвуют в разработке и не одобряли этот продукт."
LangString Conflict ${LANG_ENGLISH} "The destination already contains files from another installation. Back up your files and check $INSTDIR."
LangString Conflict ${LANG_RUSSIAN} "В целевой папке найдены файлы другой установки. Сохраните резервную копию и проверьте $INSTDIR."
LangString Busy ${LANG_ENGLISH} "Close LolyMC and other copies of its installer, check permissions and free space, and try again."
LangString Busy ${LANG_RUSSIAN} "Закройте LolyMC и другие копии установщика, проверьте права доступа и свободное место. Затем повторите попытку."

!macro Configure
    ${IfNot} ${RunningX64}
        MessageBox MB_OK|MB_ICONSTOP "LolyMC requires Windows x64." /SD IDOK
        Abort
    ${EndIf}
    SetRegView 64
    SetShellVarContext current
    StrCpy $INSTDIR "${ROOT}"
    System::Call 'kernel32::CreateMutexW(p 0, i 0, w "Local\${ID}.setup") p .r0 ?e'
    Pop $1
    ${If} $1 == 183
    ${OrIf} $0 == 0
        MessageBox MB_OK|MB_ICONSTOP "$(Busy)" /SD IDOK
        Abort
    ${EndIf}
!macroend

Function .onInit
    !insertmacro Configure
    IfFileExists "$INSTDIR\portable.txt" conflict
    ReadRegStr $0 HKCU "${KEY}" "InstallLocation"
    StrCmp $0 "$INSTDIR" done
    IfFileExists "$INSTDIR\${BIN}" conflict
    IfFileExists "$INSTDIR\Uninstall.exe" conflict
    IfFileExists "$INSTDIR\NOTICES.txt" conflict
    IfFileExists "$INSTDIR\lolymc.ico" conflict
    IfFileExists "$SMPROGRAMS\LolyMC.lnk" conflict done
conflict:
    MessageBox MB_OK|MB_ICONSTOP "$(Conflict)" /SD IDOK
    Abort
done:
FunctionEnd

Function un.onInit
    !insertmacro Configure
    ReadRegStr $0 HKCU "${KEY}" "InstallLocation"
    StrCmp $0 "$INSTDIR" done
    MessageBox MB_OK|MB_ICONSTOP "$(Conflict)" /SD IDOK
    Abort
done:
FunctionEnd

; Back up every installed file before publishing the first one. A blocked
; destination or a full disk must not leave a mix of old and new files.
!macro Backup Name Old
    ${If} ${FileExists} "$INSTDIR\${Name}"
        GetTempFileName ${Old} "$INSTDIR"
        IfErrors failed
        System::Call 'kernel32::CopyFileW(w "$INSTDIR\${Name}", w "${Old}", i 0) i .r4'
        StrCmp $4 0 failed
    ${EndIf}
!macroend

!macro Publish Temp Name
    System::Call 'kernel32::MoveFileExW(w "${Temp}", w "$INSTDIR\${Name}", i 9) i .r4'
    StrCmp $4 0 rollback
    StrCpy ${Temp} ""
!macroend

!macro Restore Temp Name Old
    ; An empty source means that this particular publication succeeded.
    ${If} ${Temp} == ""
        ${If} ${Old} == ""
            Delete "$INSTDIR\${Name}"
        ${Else}
            System::Call 'kernel32::MoveFileExW(w "${Old}", w "$INSTDIR\${Name}", i 9) i .r4'
            ; Keep the backup on disk if another process prevents recovery.
            StrCpy ${Old} ""
        ${EndIf}
    ${EndIf}
!macroend

!macro RemoveBackups
    Delete "$R4"
    Delete "$R5"
    Delete "$R6"
    Delete "$R7"
!macroend

Section
    StrCpy $R0 ""
    StrCpy $R1 ""
    StrCpy $R2 ""
    StrCpy $R3 ""
    StrCpy $R4 ""
    StrCpy $R5 ""
    StrCpy $R6 ""
    StrCpy $R7 ""
    ReadRegStr $R8 HKCU "${KEY}" "InstallLocation"
    ReadRegStr $R9 HKCU "${KEY}" "DisplayVersion"
    ; A missing InstallLocation is expected on first install.
    ClearErrors
    SetOutPath "$INSTDIR"
    IfErrors failed
    GetTempFileName $R0 "$INSTDIR"
    GetTempFileName $R1 "$INSTDIR"
    GetTempFileName $R2 "$INSTDIR"
    GetTempFileName $R3 "$INSTDIR"
    IfErrors failed
    File "/oname=$R0" "${BIN}"
    File "/oname=$R1" "NOTICES.txt"
    File "/oname=$R2" "lolymc.ico"
    WriteUninstaller "$R3"
    IfErrors failed

    !insertmacro Backup "${BIN}" $R4
    !insertmacro Backup "NOTICES.txt" $R5
    !insertmacro Backup "lolymc.ico" $R6
    !insertmacro Backup "Uninstall.exe" $R7
    WriteRegStr HKCU "${KEY}" "InstallLocation" "$INSTDIR"
    IfErrors failed
    !insertmacro Publish $R0 "${BIN}"
    !insertmacro Publish $R1 "NOTICES.txt"
    !insertmacro Publish $R2 "lolymc.ico"
    !insertmacro Publish $R3 "Uninstall.exe"
    CreateShortcut "$SMPROGRAMS\LolyMC.lnk" "$INSTDIR\${BIN}" "" "$INSTDIR\lolymc.ico"
    WriteRegStr HKCU "${KEY}" "DisplayName" "LolyMC"
    WriteRegStr HKCU "${KEY}" "Publisher" "LolyMC contributors"
    WriteRegStr HKCU "${KEY}" "DisplayVersion" "@VERSION@"
    WriteRegStr HKCU "${KEY}" "DisplayIcon" "$INSTDIR\lolymc.ico"
    WriteRegStr HKCU "${KEY}" "UninstallString" '"$INSTDIR\Uninstall.exe"'
    WriteRegStr HKCU "${KEY}" "QuietUninstallString" '"$INSTDIR\Uninstall.exe" /S'
    WriteRegDWORD HKCU "${KEY}" "NoModify" 1
    WriteRegDWORD HKCU "${KEY}" "NoRepair" 1
    IfErrors rollback
    !insertmacro RemoveBackups
    Goto done
rollback:
    !insertmacro Restore $R3 "Uninstall.exe" $R7
    !insertmacro Restore $R2 "lolymc.ico" $R6
    !insertmacro Restore $R1 "NOTICES.txt" $R5
    !insertmacro Restore $R0 "${BIN}" $R4
    ${If} $R8 == ""
        Delete "$SMPROGRAMS\LolyMC.lnk"
        DeleteRegKey HKCU "${KEY}"
    ${Else}
        WriteRegStr HKCU "${KEY}" "DisplayVersion" "$R9"
    ${EndIf}
failed:
    !insertmacro RemoveBackups
    Delete "$R0"
    Delete "$R1"
    Delete "$R2"
    Delete "$R3"
    MessageBox MB_OK|MB_ICONSTOP "$(Busy)" /SD IDOK
    Abort
done:
SectionEnd

Section "Uninstall"
    SetShellVarContext current
    SetRegView 64
    ClearErrors
    ; Delete only our own exact filenames. No recursive removal and no reboot deletion.
    Delete "$INSTDIR\${BIN}"
    IfErrors failed
    Delete "$INSTDIR\NOTICES.txt"
    Delete "$INSTDIR\lolymc.ico"
    Delete "$SMPROGRAMS\LolyMC.lnk"
    IfErrors failed
    Delete "$INSTDIR\Uninstall.exe"
    IfErrors failed
    DeleteRegKey HKCU "${KEY}"
    RMDir "$INSTDIR"
    Goto done
failed:
    MessageBox MB_OK|MB_ICONSTOP "$(Busy)" /SD IDOK
    Abort
done:
SectionEnd
