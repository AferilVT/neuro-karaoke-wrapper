{
  lib,
  rustPlatform,
  pkg-config,
  autoPatchelfHook,
  makeWrapper,
  stdenv,
  alsa-lib,
  fontconfig,
  libxkbcommon,
  libxcb,
  vulkan-loader,
  wayland,
  libx11,
  libxcursor,
  libxi,
  libxrandr,
  dbus,
  wl-clipboard,
  xclip,
  xdg-utils,
  proxy ? null,
}: let
  proxyFlags =
    lib.optionalString (proxy != null)
    (lib.concatMapStringsSep " "
      (var: "--set-default ${var} ${lib.escapeShellArg proxy}")
      ["HTTP_PROXY" "HTTPS_PROXY"]);
in
  rustPlatform.buildRustPackage {
    pname = "neuro-karaoke-wrapper";
    version = (lib.importTOML ./Desktop/Cargo.toml).workspace.package.version;

    src = ./Desktop;
    cargoLock.lockFile = ./Desktop/Cargo.lock;
    cargoBuildFlags = ["-p" "nk-gpui"];
    # The tests run in CI; several need a network or sockets.
    doCheck = false;

    nativeBuildInputs = [
      pkg-config
      autoPatchelfHook
      makeWrapper
    ];

    buildInputs = [
      alsa-lib
      fontconfig
      libxkbcommon
      libxcb
      stdenv.cc.cc.lib
    ];

    # Loaded at run time by the window layer and the tray, so not found by linking.
    runtimeDependencies = [
      fontconfig
      libxkbcommon
      wayland
      libx11
      libxcursor
      libxi
      libxrandr
      dbus
      vulkan-loader
    ];

    postInstall = ''
      install -Dm644 packaging/linux/neurokaraoke.desktop \
        $out/share/applications/neurokaraoke.desktop
      substituteInPlace $out/share/applications/neurokaraoke.desktop \
        --replace-fail "Exec=/usr/bin/neurokaraoke" "Exec=neurokaraoke"
      install -Dm644 crates/nk-gpui/assets/icon-256.png \
        $out/share/icons/hicolor/256x256/apps/neurokaraoke.png
    '';

    # Copying needs wl-copy or xclip, links need xdg-open.
    postFixup = ''
      wrapProgram $out/bin/neurokaraoke \
        --suffix PATH : ${lib.makeBinPath [wl-clipboard xclip xdg-utils]} \
        ${proxyFlags}
      ln -s neurokaraoke $out/bin/neuro-karaoke-wrapper
    '';

    meta = {
      description = "Desktop player for neurokaraoke.com";
      homepage = "https://neurokaraoke.com";
      license = lib.licenses.gpl3Only;
      mainProgram = "neurokaraoke";
      platforms = ["x86_64-linux" "aarch64-linux"];
    };
  }
