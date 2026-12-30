#!/bin/sh
# Installs the latest Verprax release for Linux or macOS, without sudo.
# The download is checked against its published SHA-256 before it is installed.
#
#   curl -fsSL https://raw.githubusercontent.com/kunalmalvi/Verprax/main/get.sh | sh
#
# VERPRAX_INSTALL_DIR changes where it goes (default: ~/.local/bin).
set -eu

fail() {
  echo "verprax install: $1" >&2
  exit 1
}

main() {
  base="${VERPRAX_BASE_URL:-https://github.com/kunalmalvi/Verprax/releases/latest/download}"
  dir="${VERPRAX_INSTALL_DIR:-$HOME/.local/bin}"

  case "$(uname -s)" in
    Linux) system=unknown-linux-musl ;;
    Darwin) system=apple-darwin ;;
    *) fail "no installer for $(uname -s); download a release or use cargo install" ;;
  esac
  case "$(uname -m)" in
    x86_64 | amd64) cpu=x86_64 ;;
    arm64 | aarch64) cpu=aarch64 ;;
    *) fail "no build for $(uname -m); use cargo install" ;;
  esac
  archive="verprax-$cpu-$system.tar.gz"

  work="$(mktemp -d)"
  trap 'rm -rf "$work"' EXIT
  curl -fsSL "$base/$archive" -o "$work/$archive" || fail "could not download $archive"
  curl -fsSL "$base/$archive.sha256" -o "$work/$archive.sha256" || fail "could not download the checksum"
  (
    cd "$work"
    if command -v sha256sum >/dev/null 2>&1; then
      sha256sum -c "$archive.sha256" >/dev/null
    else
      shasum -a 256 -c "$archive.sha256" >/dev/null
    fi
  ) || fail "checksum mismatch; nothing was installed"

  tar -xzf "$work/$archive" -C "$work"
  mkdir -p "$dir"
  mv "$work/verprax" "$dir/verprax"
  chmod 755 "$dir/verprax"
  echo "installed $("$dir/verprax" --version) to $dir/verprax"
  case ":$PATH:" in
    *":$dir:"*) ;;
    *) echo "add it to your PATH:  export PATH=\"$dir:\$PATH\"" ;;
  esac
  command -v git >/dev/null 2>&1 || echo "note: verprax needs git, which was not found"
}

# Nothing runs until the whole script has arrived.
main
