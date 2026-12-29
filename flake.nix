{
  description = "A fast, minimal Hyprland keybind cheat sheet and editor written in Rust/GTK4";

  inputs = {
    nixpkgs.url = "github:NixOS/nixpkgs/nixos-unstable";
  };

  outputs = { self, nixpkgs }:
    let
      supportedSystems = [ "x86_64-linux" "aarch64-linux" ];
      forAllSystems = nixpkgs.lib.genAttrs supportedSystems;
      nixpkgsFor = forAllSystems (system: import nixpkgs { inherit system; });
    in
    {
      packages = forAllSystems (system:
        let
          pkgs = nixpkgsFor.${system};
        in
        {
          default = pkgs.rustPlatform.buildRustPackage {
            pname = "hyprkcs";
            version = "1.26.1";

            src = let
              fs = pkgs.lib.fileset;
            in fs.toSource {
              root = ./.;
              fileset = fs.difference
                (fs.unions [
                  ./src
                  ./Cargo.toml
                  ./Cargo.lock
                ])
                ./tests;
            };

            cargoLock = {
              lockFile = ./Cargo.lock;
            };

            nativeBuildInputs = [
              pkgs.pkg-config
              pkgs.wrapGAppsHook4 # Wraps the app with necessary GTK env vars
            ];

            buildInputs = [
              pkgs.gtk4
              pkgs.libadwaita
              pkgs.gtk4-layer-shell
              pkgs.libxkbcommon
            ];

            # Evaluates hyprland.lua
            preFixup = ''
              gappsWrapperArgs+=(--prefix PATH : ${pkgs.lua5_4}/bin)
            '';

            meta = with pkgs.lib; {
              description = "A fast, minimal Hyprland keybind cheat sheet written in Rust/GTK4";
              homepage = "https://github.com/kosa12/hyprKCS";
              license = licenses.gpl3;
              maintainers = [ ]; # Add yourself if you publish to nixpkgs
            };
          };
        });

      devShells = forAllSystems (system:
        let
          pkgs = nixpkgsFor.${system};
        in
        {
          default = pkgs.mkShell {
            buildInputs = with pkgs; [
              cargo
              rustc
              rustfmt
              clippy
              rust-analyzer
              pkg-config
              gtk4
              gtk4.out # gtk4-broadwayd, the display of the GUI tests
              libadwaita
              gtk4-layer-shell
              libxkbcommon
              lua5_4
            ];
          };
        });
    };
}
