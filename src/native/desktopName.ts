/**
 * The Linux desktop entry this copy of the app was installed with: Flatpak
 * (FLATPAK_ID) and AppImage (APPIMAGE) ship cc.zrzur.ZrzurDesktop.desktop,
 * the Debian package zrzur-desktop.desktop (forge.config.ts, the AppImage
 * build script).
 */
export function linuxDesktopName(env: Record<string, string | undefined>) {
  return env.FLATPAK_ID || env.APPIMAGE
    ? "cc.zrzur.ZrzurDesktop.desktop"
    : "zrzur-desktop.desktop";
}
