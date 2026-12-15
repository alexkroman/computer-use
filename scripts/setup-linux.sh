#!/usr/bin/env bash
# Installs what `cua bench` needs on Ubuntu 24.04: a virtual display, input
# and screenshot tools, and the applications the tasks use. Needs root.
set -euo pipefail

export DEBIAN_FRONTEND=noninteractive
apt-get update -qq
apt-get install -y -qq --no-install-recommends \
  xvfb xdotool imagemagick openbox tint2 dbus-x11 wmctrl x11-utils x11-xserver-utils xclip \
  xterm pcmanfm mousepad galculator libreoffice-calc libreoffice-writer libreoffice-gtk3 \
  fonts-dejavu fonts-liberation unzip zip python3 util-linux \
  pkg-config libssl-dev

# Browser tasks need Chromium. Playwright's bundled one under /opt/pw-browsers
# is used when present; otherwise point CUA_CHROME at any Chromium or Chrome.
if ! ls /opt/pw-browsers/chromium-*/chrome-linux*/chrome >/dev/null 2>&1 \
  && ! command -v chromium >/dev/null && ! command -v chromium-browser >/dev/null \
  && ! command -v google-chrome >/dev/null; then
  echo "No Chromium found: browser tasks will fail until one is installed (set CUA_CHROME=/path/to/chrome)." >&2
fi
echo "Ready: cargo build && ./target/debug/cua bench"
