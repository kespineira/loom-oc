#!/usr/bin/env bash
set -euo pipefail

# Loom — Installer for macOS and Linux
# Usage: curl -fsSL https://raw.githubusercontent.com/kespineira/loom-oc/main/install.sh | bash

REPO="kespineira/loom-oc"
APP_NAME="Loom"

# --- Color helpers ---
RED='\033[0;31m'
GREEN='\033[0;32m'
YELLOW='\033[1;33m'
CYAN='\033[0;36m'
NC='\033[0m'

info()  { echo -e "${CYAN}ℹ  $*${NC}"; }
ok()    { echo -e "${GREEN}✓  $*${NC}"; }
warn()  { echo -e "${YELLOW}⚠  $*${NC}"; }
error() { echo -e "${RED}✗  $*${NC}"; }

# --- Detect OS and architecture ---
OS_KIND="$(uname)"
ARCH="$(uname -m)"

case "$OS_KIND" in
  Darwin) ;;
  Linux)  ;;
  *)
    error "Unsupported operating system: $OS_KIND. Loom currently supports macOS and Linux."
    exit 1
    ;;
esac

info "Detected OS: $OS_KIND, architecture: $ARCH"

# --- Fetch latest release ---
info "Fetching latest release from GitHub..."
LATEST_URL="https://api.github.com/repos/$REPO/releases/latest"
LATEST_JSON=$(curl -fsSL "$LATEST_URL" 2>/dev/null) || {
  error "Failed to fetch latest release. Check your internet connection."
  exit 1
}

LATEST_VERSION=$(echo "$LATEST_JSON" | grep -oE '"tag_name":\s*"[^"]+"' | head -1 | sed -E 's/.*"([^"]+)"$/\1/') || {
  error "Could not parse version from GitHub response."
  exit 1
}

info "Latest version: $LATEST_VERSION"

# --- Working directory ---
TMPDIR_BASE=$(mktemp -d /tmp/loom-install.XXXXXX)
trap 'rm -rf "$TMPDIR_BASE"' EXIT INT TERM

# --- Helper: pick first matching asset URL ---
pick_asset() {
  # $1 = grep -E pattern (matched against the file segment of the URL)
  echo "$LATEST_JSON" \
    | grep -oE '"browser_download_url":\s*"[^"]+"' \
    | sed -E 's/.*"([^"]+)"$/\1/' \
    | grep -E "$1" \
    | head -1 || true
}

if [[ "$OS_KIND" == "Darwin" ]]; then
  # ---------------- macOS ----------------
  INSTALL_DIR="/Applications"

  case "$ARCH" in
    arm64)  DMARCH="aarch64" ;;
    x86_64) DMARCH="x86_64" ;;
    *)
      error "Unsupported macOS architecture: $ARCH"
      exit 1
      ;;
  esac

  DMG_URL=$(pick_asset "loom_${DMARCH}|${APP_NAME}.*${DMARCH}|${DMARCH}.*\\.dmg")
  if [[ -z "$DMG_URL" ]]; then
    DMG_URL=$(pick_asset "\\.dmg$")
  fi

  if [[ -z "$DMG_URL" ]]; then
    error "Could not find a .dmg asset in release $LATEST_VERSION."
    exit 1
  fi

  info "Downloading $APP_NAME $LATEST_VERSION..."
  DMG_PATH="$TMPDIR_BASE/${APP_NAME}_${LATEST_VERSION}.dmg"
  curl -fSL -o "$DMG_PATH" "$DMG_URL" || {
    error "Download failed."
    exit 1
  }

  DMG_SIZE=$(stat -f%z "$DMG_PATH" 2>/dev/null || stat -c%s "$DMG_PATH" 2>/dev/null)
  info "Downloaded $((DMG_SIZE / 1024 / 1024))MB"

  info "Mounting installer..."
  # Parse the mount point from hdiutil's machine-readable plist output instead
  # of guessing the volume name from the DMG filename.
  MOUNT_PATH=$(hdiutil attach -nobrowse -plist "$DMG_PATH" \
    | awk '/<key>mount-point<\/key>/{getline; gsub(/[[:space:]]*<\/?string>/, ""); print; exit}')
  if [[ -z "$MOUNT_PATH" || ! -d "$MOUNT_PATH" ]]; then
    error "Failed to mount .dmg file."
    exit 1
  fi

  APP_BUNDLE=$(find "$MOUNT_PATH" -maxdepth 1 -name "*.app" -type d 2>/dev/null | head -1) || true
  if [[ -z "$APP_BUNDLE" ]]; then
    error "No .app bundle found in the installer."
    hdiutil detach "$MOUNT_PATH" -quiet 2>/dev/null || true
    exit 1
  fi

  EXISTING_APP="$INSTALL_DIR/$APP_NAME.app"
  if [[ -d "$EXISTING_APP" ]]; then
    EXISTING_VERSION=$(defaults read "$EXISTING_APP/Contents/Info.plist" CFBundleShortVersionString 2>/dev/null || echo "unknown")
    if [[ "$EXISTING_VERSION" == "${LATEST_VERSION#v}" ]]; then
      ok "Version $LATEST_VERSION is already installed. Nothing to do."
      hdiutil detach "$MOUNT_PATH" -quiet 2>/dev/null || true
      exit 0
    fi
    info "Replacing existing $APP_NAME $EXISTING_VERSION with $LATEST_VERSION..."
    rm -rf "$EXISTING_APP"
  fi

  info "Installing to $INSTALL_DIR..."
  cp -R "$APP_BUNDLE" "$INSTALL_DIR/" || {
    error "Failed to install. Check permissions for $INSTALL_DIR."
    hdiutil detach "$MOUNT_PATH" -quiet 2>/dev/null || true
    exit 1
  }
  hdiutil detach "$MOUNT_PATH" -quiet 2>/dev/null || true

  ok "Installed $APP_NAME $LATEST_VERSION to $INSTALL_DIR"

  if [[ "${1:-}" == "--open" ]]; then
    info "Opening $APP_NAME..."
    open -a "$APP_NAME"
  fi

  ok "Done! You can launch $APP_NAME from $INSTALL_DIR or Spotlight."
  info "Release notes: https://github.com/$REPO/releases/tag/$LATEST_VERSION"

else
  # ---------------- Linux ----------------
  case "$ARCH" in
    x86_64|amd64) ;;
    *)
      error "Unsupported Linux architecture: $ARCH (only x86_64 is published)."
      exit 1
      ;;
  esac

  INSTALL_DIR="${LOOM_INSTALL_DIR:-$HOME/.local/bin}"
  ICON_DIR="${LOOM_ICON_DIR:-$HOME/.local/share/icons/hicolor/512x512/apps}"
  DESKTOP_DIR="${LOOM_DESKTOP_DIR:-$HOME/.local/share/applications}"

  APPIMAGE_URL=$(pick_asset "\\.AppImage$")
  if [[ -z "$APPIMAGE_URL" ]]; then
    error "No .AppImage asset found in release $LATEST_VERSION."
    error "If you need a .deb instead, see: https://github.com/$REPO/releases/latest"
    exit 1
  fi

  info "Downloading $APP_NAME $LATEST_VERSION..."
  APPIMAGE_PATH="$TMPDIR_BASE/$(basename "$APPIMAGE_URL")"
  curl -fSL -o "$APPIMAGE_PATH" "$APPIMAGE_URL" || {
    error "Download failed."
    exit 1
  }

  APPIMAGE_SIZE=$(stat -c%s "$APPIMAGE_PATH" 2>/dev/null || stat -f%z "$APPIMAGE_PATH" 2>/dev/null)
  info "Downloaded $((APPIMAGE_SIZE / 1024 / 1024))MB"

  mkdir -p "$INSTALL_DIR"
  TARGET="$INSTALL_DIR/loom-oc"
  install -m 0755 "$APPIMAGE_PATH" "$TARGET"

  ok "Installed $APP_NAME $LATEST_VERSION to $TARGET"

  # Best-effort .desktop entry so the app shows up in launchers.
  if [[ -d "$HOME/.local/share" ]]; then
    mkdir -p "$DESKTOP_DIR" "$ICON_DIR"
    cat > "$DESKTOP_DIR/loom-oc.desktop" <<DESKTOP
[Desktop Entry]
Type=Application
Name=Loom
GenericName=OpenCode Config Editor
Comment=Visual config editor for OpenCode
Exec=$TARGET %u
Icon=loom-oc
Terminal=false
Categories=Development;Utility;
StartupWMClass=Loom
DESKTOP
    ok "Registered desktop entry at $DESKTOP_DIR/loom-oc.desktop"
  fi

  case ":$PATH:" in
    *":$INSTALL_DIR:"*) ;;
    *)
      warn "$INSTALL_DIR is not on your PATH. Add this to your shell init:"
      warn "  export PATH=\"\$HOME/.local/bin:\$PATH\""
      ;;
  esac

  ok "Done! Launch with 'loom-oc' or from your desktop launcher."
  info "Release notes: https://github.com/$REPO/releases/tag/$LATEST_VERSION"
fi
