; Runs as the installer's window opens. The function is in english.nsh, because this file is read
; before the variables it needs exist.
!define MUI_CUSTOMFUNCTION_GUIINIT PreferUpdate

!define MUI_UNICON "${TAURIDIR}\icons\icon.ico"
!define MUI_WELCOMEPAGE_TITLE "Install openclip"
!define MUI_WELCOMEPAGE_TEXT "This copies openclip, with the parts of OBS and ffmpeg it uses, into your own user folder and adds a Start menu shortcut. If Windows is missing WebView2, which draws openclip's window, it's downloaded from Microsoft.$\r$\n$\r$\nThat's all of it. openclip won't start with Windows, and it records nothing until you start the recorder.$\r$\n$\r$\nUpdating? Your clips and settings live in folders of their own, and stay as they are."
!define MUI_DIRECTORYPAGE_TEXT_TOP "openclip itself goes in this folder. Your clips don't: they go to Videos\openclip, and you can change that in the app."
