{
  projectRootFile = "flake.nix";

  programs = {
    nixfmt.enable = true;
    rustfmt.enable = true;
    prettier.enable = true;
    taplo.enable = true;
  };

  settings.global.excludes = [
    "pnpm-lock.yaml"
    "*.lock"
    ".envrc"
    "justfile"
    "LICENSE"
  ];
}
