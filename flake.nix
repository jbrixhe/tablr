{
  description = "Tablr: table booking engine for restaurants";

  inputs = {
    nixpkgs.url = "github:NixOS/nixpkgs/nixos-unstable";
    rust-overlay = {
      url = "github:oxalica/rust-overlay";
      inputs.nixpkgs.follows = "nixpkgs";
    };
    treefmt-nix = {
      url = "github:numtide/treefmt-nix";
      inputs.nixpkgs.follows = "nixpkgs";
    };
  };

  outputs =
    {
      self,
      nixpkgs,
      rust-overlay,
      treefmt-nix,
    }:
    let
      systems = [
        "x86_64-linux"
        "aarch64-linux"
        "aarch64-darwin"
        "x86_64-darwin"
      ];
      forAllSystems =
        f:
        nixpkgs.lib.genAttrs systems (
          system:
          f (
            import nixpkgs {
              inherit system;
              overlays = [ (import rust-overlay) ];
            }
          )
        );

      treefmtFor = pkgs: treefmt-nix.lib.evalModule pkgs ./treefmt.nix;
    in
    {
      devShells = forAllSystems (
        pkgs:
        let
          # Single source of truth for the Rust version, also read by rustup users.
          rust = pkgs.rust-bin.fromRustupToolchainFile ./rust-toolchain.toml;
        in
        {
          default = pkgs.mkShell {
            packages = [
              rust
              pkgs.cargo-nextest
              pkgs.cargo-deny
              pkgs.sqlx-cli
              pkgs.nodejs_24
              pkgs.pnpm
              pkgs.postgresql_18
              pkgs.just
              pkgs.sops
              pkgs.rage
              (treefmtFor pkgs).config.build.wrapper
            ];

            shellHook = ''
              export PGDATA="$PWD/.data/postgres"
              export PGHOST="$PGDATA"
              export PGUSER="postgres"
              export DATABASE_URL="postgres://postgres@localhost/tablr?host=$PGDATA"
              export TABLR_LOG_FORMAT="pretty"
            '';
          };
        }
      );

      formatter = forAllSystems (pkgs: (treefmtFor pkgs).config.build.wrapper);

      checks = forAllSystems (pkgs: {
        formatting = (treefmtFor pkgs).config.build.check self;
      });
    };
}
