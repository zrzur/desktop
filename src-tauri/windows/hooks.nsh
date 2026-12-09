; Zrzur Desktop installer hooks (NSIS, included by Tauri's installer).
;
; The Electron app was installed by Squirrel under %LOCALAPPDATA%\zrzur_desktop.
; It cannot update itself into this app, so after installing, this installer
; finds it and offers to remove it. Its settings (%APPDATA%\Zrzur) stay: this
; app reads the same settings file.
;
; Saved as UTF-8 with a byte order mark: NSIS reads it as Unicode only then.

!macro NSIS_HOOK_POSTINSTALL
  IfFileExists "$LOCALAPPDATA\zrzur_desktop\Update.exe" 0 zrzur_no_old_app
    StrCpy $R0 "An older version of Zrzur is installed on this computer. Remove it now? Your settings are kept."
    StrCmp $LANGUAGE 1025 0 +2
      StrCpy $R0 "يوجد إصدار أقدم من زرزور مثبت على هذا الحاسوب. هل تريد إزالته الآن؟ تبقى إعداداتك كما هي."
    StrCmp $LANGUAGE 1031 0 +2
      StrCpy $R0 "Auf diesem Computer ist eine ältere Version von Zrzur installiert. Jetzt entfernen? Deine Einstellungen bleiben erhalten."
    ; silent installs (updates) never ask and never remove anything
    IfSilent zrzur_no_old_app
    MessageBox MB_YESNO|MB_ICONQUESTION "$R0" /SD IDNO IDNO zrzur_no_old_app
      ExecWait '"$LOCALAPPDATA\zrzur_desktop\Update.exe" --uninstall -s'
  zrzur_no_old_app:
!macroend