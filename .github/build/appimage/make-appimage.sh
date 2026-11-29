#!/bin/sh

set -eu

ARCH=$(uname -m)
export ARCH
export OUTPATH=./dist
# no self-updater or zsync feed: Zrzur's files are not published as GitHub
# releases, so an update source here would point at nothing

cp -v ./assets/desktop/icon.svg ./AppDir/.DirIcon
cp -v ./assets/desktop/icon.svg ./AppDir/
# the desktop entry names its icon cc.zrzur.ZrzurDesktop: the file must too
cp -v ./assets/desktop/icon.svg ./AppDir/cc.zrzur.ZrzurDesktop.svg
cp -v ./cc.zrzur.ZrzurDesktop.desktop ./AppDir/

# Deploy dependencies
quick-sharun ./AppDir/bin/*

# Turn AppDir into AppImage
quick-sharun --make-appimage

# Test the app for 12 seconds, if the test fails due to the app
# having issues running in the CI use --simple-test instead
quick-sharun --test ./dist/*.AppImage