{
  description = "Space Penguin — Unofficial Linux onboard memory configurator for Flydigi controllers (CLI + GUI)";

  inputs = {
    nixpkgs.url = "github:NixOS/nixpkgs/nixos-unstable";
  };

  outputs = { self, nixpkgs }:
    let
      system = "x86_64-linux";
      pkgs = nixpkgs.legacyPackages.${system};
      guiLibs = with pkgs; [
        libGL
        libxkbcommon
        wayland
        xorg.libX11
        xorg.libXcursor
        xorg.libXi
        xorg.libXrandr
      ];
      spacePenguinPkg = pkgs.rustPlatform.buildRustPackage {
        pname = "space-penguin";
        version = "0.3.0";
        src = ./.;

        cargoLock = {
          lockFile = ./Cargo.lock;
        };

        nativeBuildInputs = with pkgs; [
          pkg-config
          makeWrapper
        ];

        buildInputs = with pkgs; [
          libusb1
          systemd
          hidapi
        ] ++ guiLibs;

        postInstall = ''
          install -Dm644 udev/99-space-penguin.rules \
            "$out/lib/udev/rules.d/99-space-penguin.rules"
          install -Dm644 packaging/space-penguin.desktop \
            "$out/share/applications/space-penguin.desktop"
          install -Dm644 packaging/space-penguin.svg \
            "$out/share/icons/hicolor/scalable/apps/space-penguin.svg"

          wrapProgram "$out/bin/spacepenguin-gui" \
            --prefix LD_LIBRARY_PATH : "${pkgs.lib.makeLibraryPath guiLibs}"
        '';

        meta = with pkgs.lib; {
          description = "Space Penguin — Unofficial Linux onboard memory configurator for Flydigi controllers (CLI + GUI)";
          license = licenses.mit;
          platforms = [ "x86_64-linux" ];
          mainProgram = "spacepenguin";
        };
      };
    in
    {
      packages.${system} = {
        default = spacePenguinPkg;
        space-penguin = spacePenguinPkg;
      };

      apps.${system} = {
        default = {
          type = "app";
          program = "${spacePenguinPkg}/bin/spacepenguin-gui";
        };
        spacepenguin = {
          type = "app";
          program = "${spacePenguinPkg}/bin/spacepenguin";
        };
      };
    };
}
