#!/usr/bin/env bash
# Installs what `cua bench` needs on Ubuntu 24.04: a virtual display, input
# and screenshot tools, and the applications the tasks use. Needs root.
set -euo pipefail

export DEBIAN_FRONTEND=noninteractive
apt-get update -qq
apt-get install -y -qq --no-install-recommends \
  xvfb xdotool imagemagick openbox tint2 dbus-x11 wmctrl x11-utils x11-xserver-utils xclip \
  xterm pcmanfm mousepad galculator libreoffice-calc libreoffice-writer libreoffice-impress libreoffice-draw libreoffice-gtk3 \
  gimp vlc ffmpeg curl \
  fonts-dejavu fonts-liberation unzip zip python3 util-linux \
  pkg-config libssl-dev

# Browser tasks need Chromium. Playwright's bundled one under /opt/pw-browsers
# is used when present; otherwise point CUA_CHROME at any Chromium or Chrome.
if ! ls /opt/pw-browsers/chromium-*/chrome-linux*/chrome >/dev/null 2>&1 \
  && ! command -v chromium >/dev/null && ! command -v chromium-browser >/dev/null \
  && ! command -v google-chrome >/dev/null; then
  echo "No Chromium found: browser tasks will fail until one is installed (set CUA_CHROME=/path/to/chrome)." >&2
fi
# VS Code tasks: the editor comes from Microsoft's package server.
if ! command -v code >/dev/null; then
  deb=$(curl -fsS https://packages.microsoft.com/repos/code/dists/stable/main/binary-amd64/Packages.gz | gunzip \
    | awk '/^Package: code$/{p=1} p&&/^Filename:/{print $2} /^$/{p=0}' | sort -V | tail -1)
  curl -fsSL -o /tmp/code.deb "https://packages.microsoft.com/repos/code/$deb"
  apt-get install -y -qq /tmp/code.deb
fi

# Only for rebuilding the click-accuracy set (evals/grounding): accessibility
# data from real windows, and Node packages for the mock screens.
if [ "${CUA_GROUNDING_TOOLS:-0}" = 1 ]; then
  apt-get install -y -qq --no-install-recommends python3-pyatspi at-spi2-core gir1.2-atspi-2.0 nodejs npm
  (cd "$(dirname "$0")/../evals/grounding" && npm ci)
fi

echo "Ready: cargo build && ./target/debug/cua bench"
