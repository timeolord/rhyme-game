{
  description = "rhyme game: freestyle over your own beats";

  inputs = {
    nixpkgs.url = "github:NixOS/nixpkgs/nixos-unstable";
    flake-utils.url = "github:numtide/flake-utils";
  };

  outputs = { self, nixpkgs, flake-utils }:
    flake-utils.lib.eachDefaultSystem (system:
      let
        pkgs = import nixpkgs { inherit system; };

        # beat this! isn't in nixpkgs, but every dep is, so build it straight from github
        beat-this = pkgs.python3Packages.buildPythonPackage {
          pname = "beat-this";
          version = "1.1.0";
          pyproject = true;
          src = pkgs.fetchFromGitHub {
            owner = "CPJKU";
            repo = "beat_this";
            rev = "b95c8ab0c58c2d9fcfd40508ae8dffbc05ac4f5c";
            hash = "sha256-bya9HP7oCq4AnTSKOkMfPnzVLlHnFhwH24AkgtlaB8Y=";
          };
          build-system = [ pkgs.python3Packages.setuptools ];
          dependencies = with pkgs.python3Packages; [ numpy torch torchaudio einops rotary-embedding-torch soxr soundfile ];
          doCheck = false;
        };

        python = pkgs.python3.withPackages (ps: [ beat-this ps.numpy ps.soundfile ps.cmudict ps.wordfreq ps.onnx ps.onnxruntime ps.onnxscript ps.safetensors ]);

        # the moby hyphenator: about 187k english words divided into syllables, public domain, from project gutenberg
        moby-hyphenator = pkgs.fetchurl {
          url = "https://www.gutenberg.org/files/3204/files/mhyph.txt";
          hash = "sha256-7rMEdMhrivNGkDXsGgkT41kFMlyohSkNud/tmIHiMKw=";
        };

        # miniquad dlopens these at runtime
        runtime_libs = with pkgs; [ libGL libx11 libxi libxcursor libxrandr libxkbcommon alsa-lib vulkan-loader ];
      in {
        devShells.default = pkgs.mkShell {
          packages = with pkgs; [ python ffmpeg cargo rustc rustfmt clippy rust-analyzer pkg-config alsa-lib dbus xvfb-run wasm-bindgen-cli binaryen deno lld ];
          LD_LIBRARY_PATH = pkgs.lib.makeLibraryPath runtime_libs;
          MOBY_HYPHENATOR = moby-hyphenator;
          # pushing main deploys the site, see _tools/hooks/pre-push
          shellHook = "git config core.hooksPath _tools/hooks";
        };
      });
}
