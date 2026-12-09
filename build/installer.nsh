; Doki 언인스톨 훅 — Tauri NSIS 템플릿(tauri-bundler src/bundle/windows/nsis/installer.nsi)이 맨 위에서 !include 하고
; Section Uninstall 의 처음(NSIS_HOOK_PREUNINSTALL)과 끝(NSIS_HOOK_POSTUNINSTALL)에 매크로를 끼워 넣는다
; (src-tauri/tauri.conf.json bundle.windows.nsis.installerHooks).
;
; 설치 폴더(%LOCALAPPDATA%\Doki)는 템플릿이 지운다. 앱 데이터(%APPDATA%·%LOCALAPPDATA% 의 ${BUNDLEID})는 사람이
; "앱 데이터 지우기" 를 골랐을 때만 템플릿이 지운다. 이 훅은 앱이 설치한 CLI 만 맡는다.
; - PREUNINSTALL: 마커를 읽고 한 번 묻는다. 앱 데이터 삭제보다 먼저 돌아 마커가 아직 있다.
; - POSTUNINSTALL: 지운다. 그 사이 템플릿의 CheckIfAppIsRunning 이 앱이 떠 있다며 멈추면 아무것도 지우지 않은 채 끝난다.
; 업데이트(/UPDATE — 새 설치기가 옛 언인스톨러를 부른다)에서는 아무것도 건드리지 않는다.
;
; 경로의 정본은 build/uninstall-targets.json 의 win 이다(대조 = src-tauri/tests/uninstall.rs).
; NSIS 상수: $APPDATA=%APPDATA% · $LOCALAPPDATA=%LOCALAPPDATA% · $PROFILE=%USERPROFILE%.
; 마커는 확정된 이름(<engine> · <engine>.config)만 본다. .pending 은 끊긴 설치의 기록이라 읽지 않는다.
; 앱은 Windows 에서 claude·codex 만 깐다(opencode 는 안내만, pi 는 npm) — 그 둘의 마커만 본다.

Var dokiClaude
Var dokiClaudeConfig
Var dokiCodex
Var dokiCodexConfig
Var dokiDeleteCli
Var dokiQuestion

; 트리 삭제. 경로 자체가 정션·심링크(reparse point)면 링크만 떼고 대상은 건드리지 않는다 — NSIS 의 RMDir /r 은
; FILE_ATTRIBUTE_DIRECTORY 만 보고 재귀해 링크를 따라 들어간다(kichik/nsis Source/exehead/util.c myDelete, 2026-09-21 확인).
; 사용자가 ~\.claude 를 다른 드라이브로 옮기고 정션을 남겼으면 그 실체가 지워진다. 0x400 = FILE_ATTRIBUTE_REPARSE_POINT.
; -1(INVALID_FILE_ATTRIBUTES) 은 없는 경로 외에 접근 거부·경로 길이 초과에서도 온다 — 판정을 못 하면 건드리지 않는다.
!macro dokiRemoveTree path
  System::Call 'kernel32::GetFileAttributes(t "${path}") i .r0'
  ${If} $0 = -1
    DetailPrint "Skipping ${path}: attributes unreadable"
  ${Else}
    IntOp $1 $0 & 0x400
    ${If} $1 <> 0
      RMDir /REBOOTOK "${path}"
    ${Else}
      RMDir /r /REBOOTOK "${path}"
    ${EndIf}
  ${EndIf}
!macroend

!macro dokiReadMarker name var
  ${If} ${FileExists} "$APPDATA\${BUNDLEID}\installed-cli\${name}"
    StrCpy ${var} "1"
    StrCpy $dokiDeleteCli "1"
  ${EndIf}
!macroend

!macro NSIS_HOOK_PREUNINSTALL
  StrCpy $dokiClaude "0"
  StrCpy $dokiClaudeConfig "0"
  StrCpy $dokiCodex "0"
  StrCpy $dokiCodexConfig "0"
  StrCpy $dokiDeleteCli "0"
  ${If} $UpdateMode <> 1
    !insertmacro dokiReadMarker "claude" $dokiClaude
    !insertmacro dokiReadMarker "claude.config" $dokiClaudeConfig
    !insertmacro dokiReadMarker "codex" $dokiCodex
    !insertmacro dokiReadMarker "codex.config" $dokiCodexConfig

    ; 사람이 보는 언인스톨이면 한 번 묻는다. 무인(/S)·passive(/P)는 묻지 않고 지운다 — 마커가 있는 것은 이 앱이 깐 것이다.
    ; 점프는 레이블로 — 상대 오프셋(+2)은 사이에 한 줄만 끼어도 "아니오"가 삭제로 뒤집힌다.
    ${If} $dokiDeleteCli == "1"
    ${AndIfNot} ${Silent}
    ${AndIf} $PassiveMode <> 1
      StrCpy $dokiQuestion "Doki 가 설치한 Claude·Codex CLI 도 같이 지울까요?$\r$\nAlso remove the Claude/Codex CLI that Doki installed?"
      ${If} $dokiClaudeConfig == "1"
      ${OrIf} $dokiCodexConfig == "1"
        StrCpy $dokiQuestion "$dokiQuestion$\r$\n$\r$\n설정·대화 기록(%USERPROFILE%\.claude, \.codex)도 Doki 가 만든 것이라 같이 지웁니다.$\r$\nTheir settings and chat history (%USERPROFILE%\.claude, \.codex) were created by Doki and go too."
      ${EndIf}
      MessageBox MB_YESNO|MB_ICONQUESTION|MB_DEFBUTTON2 \
        "$dokiQuestion$\r$\n$\r$\n아니오를 누르면 CLI 는 남고 Doki 만 지워집니다.$\r$\nChoose No to keep the CLI and remove only Doki." \
        IDYES dokiCliConfirmed
      StrCpy $dokiDeleteCli "0"
      dokiCliConfirmed:
    ${EndIf}
  ${EndIf}
!macroend

!macro NSIS_HOOK_POSTUNINSTALL
  ; 업데이트면 PRE 가 $dokiDeleteCli 를 0 으로 두어 여기서 아무것도 안 한다
  ${If} $dokiDeleteCli == "1"
    ; 실행 중인 claude.exe 는 Delete 가 실패한다 — /REBOOTOK 이면 재부팅 때 지워진다. 그때까지는 잔여물 검사가 잡는다.
    ${If} $dokiClaude == "1"
      DetailPrint "Removing Claude CLI installed by Doki"
      Delete /REBOOTOK "$PROFILE\.local\bin\claude.exe"
      !insertmacro dokiRemoveTree "$PROFILE\.local\share\claude"
      !insertmacro dokiRemoveTree "$PROFILE\.local\state\claude"
      !insertmacro dokiRemoveTree "$PROFILE\.cache\claude"
    ${EndIf}
    ${If} $dokiClaudeConfig == "1"
      DetailPrint "Removing Claude settings created by Doki"
      !insertmacro dokiRemoveTree "$PROFILE\.claude"
      Delete /REBOOTOK "$PROFILE\.claude.json"
    ${EndIf}
    ; Codex: 실체(standalone)를 먼저 지운다. Programs\OpenAI\Codex\bin 은 그 안을 가리키는 정션이라 실체가 사라진 뒤에는
    ; 끊어진 링크다 — 부모를 재귀 삭제해도 따라갈 곳이 없다. (standalone 이 잠겨 재부팅으로 밀리면 정션을 따라가지만
    ; 그 안도 같은 codex 마커의 삭제 대상이라 피해 범위가 늘지 않는다. dokiRemoveTree 는 최상위 경로의 링크만 본다.)
    ${If} $dokiCodex == "1"
      DetailPrint "Removing Codex CLI installed by Doki"
      !insertmacro dokiRemoveTree "$PROFILE\.codex\packages\standalone"
      !insertmacro dokiRemoveTree "$LOCALAPPDATA\Programs\OpenAI\Codex"
    ${EndIf}
    ${If} $dokiCodexConfig == "1"
      DetailPrint "Removing Codex settings created by Doki"
      !insertmacro dokiRemoveTree "$PROFILE\.codex"
    ${EndIf}
    ; 앱 데이터를 남기는 언인스톨이면 마커도 남는다 — 지운 CLI 의 마커를 지워야 나중에 사람이 직접 깐 같은 CLI 를
    ; 다음 언인스톨이 "앱이 깐 것" 으로 보고 지우지 않는다
    Delete "$APPDATA\${BUNDLEID}\installed-cli\*"
    ; 잠긴 파일(실행 중인 claude.exe)은 재부팅 때 지워진다 — 로그에 남겨야 잔여물 검사 결과를 읽을 수 있다
    IfRebootFlag 0 +2
      DetailPrint "Some CLI files are in use and will be removed after a reboot"
  ${EndIf}
!macroend