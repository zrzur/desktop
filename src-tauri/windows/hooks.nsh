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
    StrCmp $LANGUAGE 1036 0 +2
      StrCpy $R0 "Une ancienne version de Zrzur est installée sur cet ordinateur. La supprimer maintenant ? Vos réglages sont conservés."
    StrCmp $LANGUAGE 1034 0 +2
      StrCpy $R0 "Hay una versión anterior de Zrzur instalada en este ordenador. ¿Quitarla ahora? Tus ajustes se conservan."
    StrCmp $LANGUAGE 1049 0 +2
      StrCpy $R0 "На этом компьютере установлена более старая версия Zrzur. Удалить её сейчас? Ваши настройки сохранятся."
    StrCmp $LANGUAGE 2052 0 +2
      StrCpy $R0 "此电脑上安装了旧版 Zrzur。现在移除吗？你的设置会保留。"
    ; silent installs (updates) never ask and never remove anything
    IfSilent zrzur_no_old_app
    MessageBox MB_YESNO|MB_ICONQUESTION "$R0" /SD IDNO IDNO zrzur_no_old_app
      ExecWait '"$LOCALAPPDATA\zrzur_desktop\Update.exe" --uninstall -s'
  zrzur_no_old_app:
!macroend