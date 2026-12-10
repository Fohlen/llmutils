class Llmutils < Formula
  desc "Small, focused, composable Unix utilities for interacting with LLMs"
  homepage "https://github.com/OWNER/llmutils"
  # TODO: replace OWNER, tag, and sha256 once a release tarball is published
  url "https://github.com/OWNER/llmutils/archive/refs/tags/v0.6.1.tar.gz"
  sha256 "REPLACE_WITH_TARBALL_SHA256"
  license "MIT"

  depends_on "pandoc" => :build
  depends_on "rust" => :build

  HTTP_BINS = %w[lmodels lchat lembed ldecide].freeze
  PLUMBING_BINS = %w[ltext lthink lmeta lschema lmsg lattach lflags ltools lcalls].freeze

  def install
    system "cargo", "build", "--release", "--locked", "--no-default-features", "--bins"
    system "cargo", "build", "--release", "--locked", *HTTP_BINS.flat_map { |b| ["--bin", b] }
    system "./scripts/build-man.sh"

    (HTTP_BINS + PLUMBING_BINS).each do |name|
      bin.install "target/release/#{name}"
      man1.install "man/#{name}.1"
    end
  end

  test do
    assert_match version.to_s, shell_output("#{bin}/lchat --version")
    out = shell_output("#{bin}/lmsg 'hello'")
    assert_match '"hello"', out
  end
end
