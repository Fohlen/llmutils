class Llmutils < Formula
  desc "Small, focused, composable Unix utilities for interacting with LLMs"
  homepage "https://github.com/Fohlen/llmutils"
  url "https://github.com/Fohlen/llmutils/archive/refs/tags/v0.7.0.tar.gz"
  sha256 "b8d119f9ed25b687f08801c2fea2fc8168fe4de9d7bba03890fdbe02fd28412f"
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
