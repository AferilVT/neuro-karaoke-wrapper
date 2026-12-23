{
  lib,
  mkShell,
  callPackage,
}: let
  package = callPackage ./package.nix {};
in
  mkShell {
    inputsFrom = [package];
    LD_LIBRARY_PATH = lib.makeLibraryPath package.runtimeDependencies;
  }
