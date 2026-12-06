Unicode true
ManifestDPIAware true
RequestExecutionLevel user
SetCompressor /SOLID lzma
!include MUI2.nsh
!include LogicLib.nsh
!include nsDialogs.nsh
!include x64.nsh
!include WinVer.nsh
!include FileFunc.nsh
!include Win\COM.nsh
!include Win\Propkey.nsh

!define VERSION "2.6.3"
!define ARP "Software\Microsoft\Windows\CurrentVersion\Uninstall\Tinglu"
!define STARTUP_KEY "Software\Microsoft\Windows\CurrentVersion\Run"
!define STARTUP_VALUE "Tinglu.Desktop"
!define STARTUP_COMMAND '$\"$INSTDIR\app\Voice.exe$\" --autostart'

Var startupChoice
Var startupCheckbox

Name "Voice"
OutFile "..\dist\Voice-Setup-${VERSION}-x64.exe"
InstallDir "$LOCALAPPDATA\Programs\Tinglu"
BrandingText "Voice ${VERSION}"
VIProductVersion "${VERSION}.0"
VIAddVersionKey /LANG=2052 "ProductName" "Voice"
VIAddVersionKey /LANG=2052 "FileDescription" "Voice 离线语音输入安装程序"
VIAddVersionKey /LANG=2052 "FileVersion" "${VERSION}"
VIAddVersionKey /LANG=2052 "LegalCopyright" "第三方许可随程序安装"
ShowInstDetails nevershow
ShowUninstDetails nevershow
!define MUI_ICON "..\Tinglu\tinglu.ico"
!define MUI_UNICON "..\Tinglu\tinglu.ico"
!define MUI_WELCOMEFINISHPAGE_BITMAP "wizard.bmp"
!define MUI_ABORTWARNING
!define MUI_WELCOMEPAGE_TITLE "安装 Voice"
!define MUI_WELCOMEPAGE_TEXT "本地语音输入工具，适用于 Windows 10 及以上的 64 位系统。$\r$\n$\r$\n语音模型可在设置中按需下载，下载后在本地识别。安装无需管理员权限。安装完成后可在开始菜单搜索“Voice”。"
!insertmacro MUI_PAGE_WELCOME
Page custom StartupOptions SaveStartupChoice
!insertmacro MUI_PAGE_INSTFILES
!define MUI_FINISHPAGE_RUN "$INSTDIR\app\Voice.exe"
!define MUI_FINISHPAGE_RUN_TEXT "打开 Voice"
!insertmacro MUI_PAGE_FINISH
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_LANGUAGE "SimpChinese"

!macro Fail message
    DetailPrint "${message}"
    MessageBox MB_OK|MB_ICONSTOP "${message}" /SD IDOK
    SetErrorLevel 1
    Abort
!macroend

!macro RemoveStartup
    ReadRegStr $0 HKCU "${STARTUP_KEY}" "${STARTUP_VALUE}"
    ${If} $0 == '${STARTUP_COMMAND}'
        ClearErrors
        DeleteRegValue HKCU "${STARTUP_KEY}" "${STARTUP_VALUE}"
        ${If} ${Errors}
            !insertmacro Fail "无法关闭 Voice 开机自启动。"
        ${EndIf}
    ${EndIf}
!macroend

; Delete only shipped files. User settings, external models and unknown files are not ours.
!macro RemovePayload dir
    Delete "${dir}\Native.ahk"
    Delete "${dir}\Tinglu.ahk"
    Delete "${dir}\Tinglu.exe"
    Delete "${dir}\Voice.exe"
    Delete "${dir}\tinglu.ico"
    Delete "${dir}\tinglu-neutral.ico"
    Delete "${dir}\engine\ggml.dll"
    Delete "${dir}\engine\ggml-base.dll"
    Delete "${dir}\engine\ggml-cpu.dll"
    Delete "${dir}\engine\whisper.dll"
    Delete "${dir}\engine\whisper-cli.exe"
    Delete "${dir}\engine\msvcp140.dll"
    Delete "${dir}\engine\vcruntime140.dll"
    Delete "${dir}\engine\vcruntime140_1.dll"
    Delete "${dir}\models\ggml-tiny-q5_1.bin"
    Delete "${dir}\licenses\AutoHotkey.txt"
    Delete "${dir}\licenses\GPUI.txt"
    Delete "${dir}\licenses\Voice.txt"
    Delete "${dir}\licenses\Whisper.txt"
    Delete "${dir}\licenses\whisper.cpp.txt"
    Delete "${dir}\sherpa\sherpa-onnx.exe"
    Delete "${dir}\sherpa\sherpa-onnx-c-api.dll"
    Delete "${dir}\sherpa\sherpa-onnx-offline.exe"
    Delete "${dir}\sherpa\onnxruntime.dll"
    Delete "${dir}\sherpa\onnxruntime_providers_shared.dll"
    Delete "${dir}\licenses\Sherpa-ONNX.txt"
    Delete "${dir}\licenses\ONNX-Runtime.txt"
    Delete "${dir}\licenses\ONNX-Runtime-ThirdPartyNotices.txt"
    Delete "${dir}\licenses\SenseVoice-Model-License.txt"
    RMDir "${dir}\sherpa"
    RMDir "${dir}\engine"
    RMDir "${dir}\models"
    RMDir "${dir}\licenses"
    RMDir "${dir}"
!macroend

!macro SetupContext
    SetShellVarContext current
    SetRegView 64
    ; An installation belongs to the current user, even when /D is supplied.
    StrCpy $INSTDIR "$LOCALAPPDATA\Programs\Tinglu"
    System::Call 'kernel32::CreateMutexW(p0,i0,w "Local\Tinglu.Setup.1")p.r0 ?e'
    Pop $1
    ${If} $0 = 0
    ${OrIf} $1 = 183
        !insertmacro Fail "另一个安装或卸载操作正在进行。请稍后重试。"
    ${EndIf}
!macroend

!macro CheckUnused path
    ${If} ${FileExists} "${path}"
        System::Call 'kernel32::CreateFileW(w "${path}",i 0x40000000,i 7,p0,i 3,i 0,p0)p.r0'
        ${If} $0 P= -1
            !insertmacro Fail "程序文件正在使用或不可写。请从 Voice 托盘菜单退出后再试。"
        ${EndIf}
        System::Call 'kernel32::CloseHandle(p r0)'
    ${EndIf}
!macroend

; Explorer groups task buttons by AppUserModelID. Match the ID set by the running
; process so it does not reuse the inferred group created by older releases.
Function SetShortcutIdentity
    System::Call 'shell32::SHGetPropertyStoreFromParsingName(w "$SMPROGRAMS\Voice.lnk", p 0, i 2, g "${IID_IPropertyStore}", *p .r0)i.r1'
    ${If} $1 < 0
        !insertmacro Fail "无法设置开始菜单快捷方式标识。"
    ${EndIf}
    System::Call '*${SYSSTRUCT_PROPERTYKEY}(${PKEY_AppUserModel_ID})p.r2'
    System::Call 'shlwapi::SHStrDupW(w "Tinglu.Desktop", *p .r4)i.r1'
    ${If} $1 >= 0
        System::Call '*${SYSSTRUCT_PROPVARIANT}(${VT_LPWSTR},,p r4)p.r3'
        ${IPropertyStore::SetValue} $0 '($2,$3).r1'
        ${If} $1 >= 0
            ${IPropertyStore::Commit} $0 '().r1'
        ${EndIf}
        System::Free $3
        System::Call 'ole32::CoTaskMemFree(p r4)'
    ${EndIf}
    System::Free $2
    ${IUnknown::Release} $0 ""
    ${If} $1 < 0
        !insertmacro Fail "无法保存任务栏应用标识。"
    ${EndIf}
FunctionEnd

Function StartupOptions
    !insertmacro MUI_HEADER_TEXT "启动选项" "选择 Voice 是否随 Windows 启动"
    nsDialogs::Create 1018
    Pop $0
    ${If} $0 == error
        Abort
    ${EndIf}
    ${NSD_CreateCheckbox} 0 0 100% 14u "开机自启动"
    Pop $startupCheckbox
    ${If} $startupChoice == ""
        ReadRegStr $1 HKCU "${STARTUP_KEY}" "${STARTUP_VALUE}"
        ${If} $1 == '${STARTUP_COMMAND}'
            ${NSD_Check} $startupCheckbox
        ${EndIf}
    ${Else}
        ${NSD_SetState} $startupCheckbox $startupChoice
    ${EndIf}
    ${NSD_CreateLabel} 12u 20u 100% 22u "登录 Windows 后，Voice 会在托盘中运行。"
    Pop $0
    nsDialogs::Show
FunctionEnd

Function SaveStartupChoice
    ${NSD_GetState} $startupCheckbox $startupChoice
FunctionEnd

Function .onInit
    ${IfNot} ${AtLeastWin10}
    ${OrIfNot} ${RunningX64}
        !insertmacro Fail "Voice 需要 Windows 10 或更高版本的 64 位系统。"
    ${EndIf}
    !insertmacro SetupContext
FunctionEnd

Function un.onInit
    !insertmacro SetupContext
    ReadRegStr $0 HKCU "${ARP}" "InstallLocation"
    ${If} $0 != $INSTDIR
        !insertmacro Fail "未找到当前用户的 Voice 安装记录。"
    ${EndIf}
FunctionEnd

Section "Voice"
    ReadRegStr $0 HKCU "${ARP}" "InstallLocation"
    ${If} $0 != $INSTDIR
    ${AndIf} ${FileExists} "$INSTDIR\*.*"
        !insertmacro Fail "安装目录已存在且不属于本安装程序。请先移走该目录。"
    ${EndIf}
    !insertmacro CheckUnused "$INSTDIR\app\Voice.exe"
    !insertmacro CheckUnused "$INSTDIR\app\Tinglu.exe"
    !insertmacro CheckUnused "$INSTDIR\app\engine\whisper-cli.exe"
    !insertmacro CheckUnused "$INSTDIR\app\sherpa\sherpa-onnx.exe"
    !insertmacro CheckUnused "$INSTDIR\app\sherpa\sherpa-onnx-offline.exe"
    ; Recover the committed version if an earlier upgrade stopped between renames.
    ${IfNot} ${FileExists} "$INSTDIR\app\Voice.exe"
    ${AndIfNot} ${FileExists} "$INSTDIR\app\Tinglu.exe"
        ${If} ${FileExists} "$INSTDIR\previous\Voice.exe"
        ${OrIf} ${FileExists} "$INSTDIR\previous\Tinglu.exe"
            ClearErrors
            Rename "$INSTDIR\previous" "$INSTDIR\app"
            ${If} ${Errors}
                !insertmacro Fail "无法恢复上次安装。请检查目录权限。"
            ${EndIf}
        ${EndIf}
    ${EndIf}
    !insertmacro RemovePayload "$INSTDIR\previous"
    ${If} ${FileExists} "$INSTDIR\previous\*.*"
        !insertmacro Fail "previous 目录内有额外文件，请先移走后再更新。"
    ${EndIf}
    ; Retain directory ownership if extraction is interrupted on the first install.
    ClearErrors
    WriteRegStr HKCU "${ARP}" "InstallLocation" "$INSTDIR"
    ${If} ${Errors}
        !insertmacro Fail "无法写入当前用户的安装记录。"
    ${EndIf}
    ; Preserve the legacy model before replacing the application directory.
    ReadRegStr $0 HKCU "${ARP}" "DisplayVersion"
    ${If} $0 != "${VERSION}"
    ${AndIf} ${FileExists} "$INSTDIR\app\models\ggml-tiny-q5_1.bin"
    ${AndIfNot} ${FileExists} "$LOCALAPPDATA\Tinglu\models\ggml-tiny-q5_1.bin"
        ClearErrors
        CreateDirectory "$LOCALAPPDATA\Tinglu\models"
        CopyFiles /SILENT "$INSTDIR\app\models\ggml-tiny-q5_1.bin" "$LOCALAPPDATA\Tinglu\models"
        ${If} ${Errors}
            Delete "$LOCALAPPDATA\Tinglu\models\ggml-tiny-q5_1.bin"
            !insertmacro Fail "无法保留旧版模型。请检查磁盘空间和目录权限后重试。"
        ${EndIf}
    ${EndIf}
    Delete "$INSTDIR\staging\models\ggml-tiny-q5_1.bin"
    RMDir "$INSTDIR\staging\models"
    SetOutPath "$INSTDIR\staging"
    Delete "$INSTDIR\staging\Tinglu.exe"
    File "..\target\release\Voice.exe"
    ; Shell caches icons by location. Give the grayscale artwork its own cache key.
    File /oname=tinglu-neutral.ico "..\Tinglu\tinglu.ico"
    SetOutPath "$INSTDIR\staging\engine"
    File "..\Tinglu\engine\*"

    SetOutPath "$INSTDIR\staging\sherpa"
    File "..\Tinglu\sherpa\sherpa-onnx-c-api.dll"
    File "..\Tinglu\sherpa\sherpa-onnx-offline.exe"
    File "..\Tinglu\sherpa\onnxruntime.dll"
    File "..\Tinglu\sherpa\onnxruntime_providers_shared.dll"
    SetOutPath "$INSTDIR\staging\licenses"
    File "..\Tinglu\licenses\Whisper.txt"
    File "..\Tinglu\licenses\whisper.cpp.txt"
    File "..\Tinglu\licenses\GPUI.txt"
    File /oname=Voice.txt "..\LICENSE"
    File "..\Tinglu\licenses\Sherpa-ONNX.txt"
    File "..\Tinglu\licenses\ONNX-Runtime.txt"
    File "..\Tinglu\licenses\ONNX-Runtime-ThirdPartyNotices.txt"
    File "..\Tinglu\licenses\SenseVoice-Model-License.txt"
    SetOutPath "$INSTDIR"
    ClearErrors
    ${If} ${FileExists} "$INSTDIR\app\Voice.exe"
    ${OrIf} ${FileExists} "$INSTDIR\app\Tinglu.exe"
        Rename "$INSTDIR\app" "$INSTDIR\previous"
        ${If} ${Errors}
            !insertmacro Fail "无法更新正在使用的程序目录。"
        ${EndIf}
    ${EndIf}
    Rename "$INSTDIR\staging" "$INSTDIR\app"
    ${If} ${Errors}
        Rename "$INSTDIR\previous" "$INSTDIR\app"
        !insertmacro Fail "无法写入新版本。"
    ${EndIf}
    ClearErrors
    WriteUninstaller "$INSTDIR\Uninstall.exe"
    SetOutPath "$INSTDIR\app"
    CreateShortcut "$SMPROGRAMS\Voice.lnk" "$INSTDIR\app\Voice.exe" "" "$INSTDIR\app\tinglu-neutral.ico"
    WriteRegStr HKCU "Software\Classes\AppUserModelId\Tinglu.Desktop" "DisplayName" "Voice"
    WriteRegStr HKCU "Software\Classes\AppUserModelId\Tinglu.Desktop" "IconUri" "$INSTDIR\app\tinglu-neutral.ico"
    Call SetShortcutIdentity
    WriteRegStr HKCU "${ARP}" "DisplayName" "Voice"
    WriteRegStr HKCU "${ARP}" "DisplayVersion" "${VERSION}"
    WriteRegStr HKCU "${ARP}" "DisplayIcon" "$INSTDIR\app\tinglu-neutral.ico"
    WriteRegStr HKCU "${ARP}" "InstallLocation" "$INSTDIR"
    WriteRegStr HKCU "${ARP}" "UninstallString" '$\"$INSTDIR\Uninstall.exe$\"'
    WriteRegStr HKCU "${ARP}" "QuietUninstallString" '$\"$INSTDIR\Uninstall.exe$\" /S'
    WriteRegDWORD HKCU "${ARP}" "NoModify" 1
    WriteRegDWORD HKCU "${ARP}" "NoRepair" 1
    ${If} ${Errors}
        !insertmacro Fail "程序文件已写入，但系统安装信息未写入完整。请重试安装。"
    ${EndIf}
    ; If the installer page was skipped, preserve the existing setting.
    ${If} $startupChoice == ${BST_CHECKED}
        ClearErrors
        WriteRegStr HKCU "${STARTUP_KEY}" "${STARTUP_VALUE}" '${STARTUP_COMMAND}'
        ${If} ${Errors}
            !insertmacro Fail "无法开启 Voice 开机自启动。"
        ${EndIf}
    ${ElseIf} $startupChoice == ${BST_UNCHECKED}
        !insertmacro RemoveStartup
    ${EndIf}
    Delete "$SMPROGRAMS\听录.lnk"
    System::Call 'shell32::SHChangeNotify(i 0x2000, i 5, w "$SMPROGRAMS\Voice.lnk", p 0)'
    !insertmacro RemovePayload "$INSTDIR\previous"
    SetOutPath "$TEMP"
    ${GetSize} "$INSTDIR" "/S=0K" $0 $1 $2
    WriteRegDWORD HKCU "${ARP}" "EstimatedSize" $0
SectionEnd

Section "Uninstall"
    !insertmacro CheckUnused "$INSTDIR\app\Voice.exe"
    !insertmacro CheckUnused "$INSTDIR\app\Tinglu.exe"
    !insertmacro CheckUnused "$INSTDIR\app\engine\whisper-cli.exe"
    !insertmacro CheckUnused "$INSTDIR\app\sherpa\sherpa-onnx.exe"
    !insertmacro CheckUnused "$INSTDIR\app\sherpa\sherpa-onnx-offline.exe"
    !insertmacro RemoveStartup
    SetOutPath "$TEMP"
    !insertmacro RemovePayload "$INSTDIR\app"
    !insertmacro RemovePayload "$INSTDIR\previous"
    !insertmacro RemovePayload "$INSTDIR\staging"
    Delete "$SMPROGRAMS\Voice.lnk"
    Delete "$SMPROGRAMS\听录.lnk"
    DeleteRegKey HKCU "Software\Classes\AppUserModelId\Tinglu.Desktop"
    DeleteRegKey HKCU "${ARP}"
    Delete "$INSTDIR\Uninstall.exe"
    RMDir "$INSTDIR"
SectionEnd