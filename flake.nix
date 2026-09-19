{
  inputs = {
    nixpkgs.url = "github:NixOS/nixpkgs/nixos-unstable";
    rust-overlay = {
      url = "github:oxalica/rust-overlay";
      inputs.nixpkgs.follows = "nixpkgs";
    };
  };

  outputs =
    {
      self,
      nixpkgs,
      rust-overlay,
    }:
    let
      systems = [
        "x86_64-linux"
        "aarch64-linux"
        "x86_64-darwin"
        "aarch64-darwin"
      ];
      forAllSystems = f: nixpkgs.lib.genAttrs systems (system: f system);
    in
    {
      devShells = forAllSystems (
        system:
        let
          pkgs = import nixpkgs {
            inherit system;
            overlays = [ rust-overlay.overlays.default ];
          };
          rust = pkgs.rust-bin.stable.latest.default.override {
            extensions = [ "rust-src" ];
          };
          # rust = pkgs.rust-bin.selectLatestNightlyWith (
          #   toolchain:
          #   toolchain.default.override {
          #     extensions = [ "rust-src" ];
          #   }
          # );
          # Runtime libraries eframe/winit/glow dlopen on Linux.
          runtimeLibs =
            with pkgs;
            lib.optionals stdenv.isLinux [
              wayland
              libxkbcommon
              libGL
              libxkbcommon
              xorg.libX11
              xorg.libXcursor
              xorg.libXi
              xorg.libXrandr
              fontconfig
            ];
          libPath = pkgs.lib.makeLibraryPath runtimeLibs;
        in
        {
          default = pkgs.mkShell {
            nativeBuildInputs = [
              rust
              pkgs.pkg-config
              pkgs.python3
            ];
            buildInputs = runtimeLibs;
            LD_LIBRARY_PATH = libPath;
          };
        }
      );
    };
}
