; What the installer says, on top of the texts that come with NSIS.
; The names, misspellings included, are the ones Tauri's installer looks up.

LangString addOrReinstall ${LANG_ENGLISH} "Repair it by installing it again"
LangString alreadyInstalled ${LANG_ENGLISH} "openclip is already installed"
LangString alreadyInstalledLong ${LANG_ENGLISH} "${PRODUCTNAME} ${VERSION} is already on this PC. Your clips and settings are kept in their own folders, and repairing leaves them alone."
LangString appRunning ${LANG_ENGLISH} "{{product_name}} is running. Please quit it from its tray icon, then try again."
LangString appRunningOkKill ${LANG_ENGLISH} "{{product_name}} is still running and has to close first.$\n$\nIf it's recording a session, choose Cancel and end the session, or it may be lost. Otherwise choose OK to close it."
LangString chooseHowToInstall ${LANG_ENGLISH} "Choose how to install version ${VERSION}."
LangString chooseMaintenanceOption ${LANG_ENGLISH} "Choose what to do."
LangString createDesktop ${LANG_ENGLISH} "Create desktop shortcut"
LangString deleteAppData ${LANG_ENGLISH} "Also delete settings and clip titles. Your clips and their copies are kept."
LangString dontUninstall ${LANG_ENGLISH} "Install over it and keep your settings (recommended)"
LangString dontUninstallDowngrade ${LANG_ENGLISH} "Install over it (not available for an older version)"
LangString failedToKillApp ${LANG_ENGLISH} "{{product_name}} didn't close. Please quit it from its tray icon, then try again."
LangString installingWebview2 ${LANG_ENGLISH} "Installing Microsoft Edge WebView2..."
LangString newerVersionInstalled ${LANG_ENGLISH} "A newer version of ${PRODUCTNAME} is on this PC. Going back to ${VERSION} can work, but settings added since then may be ignored. Your clips aren't touched either way."
LangString noPermissionToCloseApp ${LANG_ENGLISH} "{{product_name}} is running as administrator, so the installer can't close it. Please quit it from its tray icon, then try again."
LangString older ${LANG_ENGLISH} "older"
LangString olderOrUnknownVersionInstalled ${LANG_ENGLISH} "An $ExistingVersionKind version of ${PRODUCTNAME} is on this PC. Your clips aren't touched either way."
LangString silentDowngrades ${LANG_ENGLISH} "A newer version is already installed.$\n"
LangString unableToUninstall ${LANG_ENGLISH} "The old version could not be uninstalled."
LangString uninstallApp ${LANG_ENGLISH} "Uninstall ${PRODUCTNAME}"
LangString uninstallBeforeInstalling ${LANG_ENGLISH} "Uninstall the old version first"
LangString unknown ${LANG_ENGLISH} "unknown"
LangString webview2AbortError ${LANG_ENGLISH} "Microsoft Edge WebView2 could not be installed, and openclip's window needs it. Check your connection and run the installer again."
LangString webview2DownloadError ${LANG_ENGLISH} "Downloading WebView2 failed: $Webview2DownloadResult"
LangString webview2DownloadSuccess ${LANG_ENGLISH} "WebView2 downloaded"
LangString webview2Downloading ${LANG_ENGLISH} "Windows is missing WebView2, which draws openclip's window. Downloading it from Microsoft..."
LangString webview2InstallError ${LANG_ENGLISH} "Installing WebView2 failed with code $Webview2InstallExitCode"
LangString webview2InstallSuccess ${LANG_ENGLISH} "WebView2 installed"

; Tauri suggests uninstalling the old version before an update. Installing over it is simpler and
; can't touch the settings, so suggest that.
Function PreferUpdate
  ReadRegStr $ExistingVersion SHCTX "${UNINSTKEY}" "DisplayVersion"
  ${If} $ExistingVersion != ""
  ${AndIf} $ExistingVersion != "${VERSION}"
    StrCpy $ReinstallPageCheck 2
  ${EndIf}
FunctionEnd
