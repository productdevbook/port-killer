#!/usr/bin/env bash
# Print the Homebrew formula for a pk release.
#
#   formula.sh <version> <SHA256SUMS> [base-url]
#
# The archives are the ones release-cli.yml publishes:
# pk-<version>-<target>.tar.gz, each with pk, pkd and completions/.
set -euo pipefail

VERSION="$1"
SUMS="$2"
BASE="${3:-https://github.com/productdevbook/port-killer/releases/download/pk-v$VERSION}"

sha() {
  local file="pk-$VERSION-$1.tar.gz"
  local sum
  sum=$(awk -v f="$file" '$2 == f || $2 == "*" f { print $1 }' "$SUMS")
  [ -n "$sum" ] || { echo "no checksum for $file in $SUMS" >&2; exit 1; }
  echo "$sum"
}

cat <<RUBY
class Pk < Formula
  desc "See and stop what is running on your ports (PortKiller CLI and daemon)"
  homepage "https://github.com/productdevbook/port-killer"
  license "MIT"

  on_macos do
    on_arm do
      url "$BASE/pk-$VERSION-aarch64-apple-darwin.tar.gz"
      sha256 "$(sha aarch64-apple-darwin)"
    end
    on_intel do
      url "$BASE/pk-$VERSION-x86_64-apple-darwin.tar.gz"
      sha256 "$(sha x86_64-apple-darwin)"
    end
  end

  on_linux do
    on_arm do
      url "$BASE/pk-$VERSION-aarch64-unknown-linux-gnu.tar.gz"
      sha256 "$(sha aarch64-unknown-linux-gnu)"
    end
    on_intel do
      url "$BASE/pk-$VERSION-x86_64-unknown-linux-gnu.tar.gz"
      sha256 "$(sha x86_64-unknown-linux-gnu)"
    end
  end

  def install
    bin.install "pk", "pkd"
    bash_completion.install "completions/pk.bash" => "pk"
    zsh_completion.install "completions/_pk"
    fish_completion.install "completions/pk.fish"
  end

  service do
    run [opt_bin/"pkd"]
    keep_alive successful_exit: false
    log_path var/"log/pkd.log"
    error_log_path var/"log/pkd.log"
  end

  def caveats
    <<~EOS
      Start the daemon at login with either:
        brew services start pk
        pk daemon install
      pk works without it for listing and killing; history, automations
      and routes need it.
    EOS
  end

  test do
    assert_match version.to_s, shell_output("#{bin}/pk --version")
    assert_match "pk", shell_output("#{bin}/pk completions bash")
  end
end
RUBY
