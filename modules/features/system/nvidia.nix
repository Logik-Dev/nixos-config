{
  flake.modules.nixos.nvidia =
    {
      config,
      lib,
      pkgs,
      ...
    }:
    let
      # La P4000 est Pascal : sm_61 est la dernière architecture supportée
      # par CUDA 12.9, que nixpkgs 26.11 a remplacé par 13.4 (sm_75+) pour
      # l'alias `cudatoolkit`. Tout le CUDA de l'hôte reste donc en 12.9 —
      # cohérent avec `ollama.nix`, qui épingle la même boîte à outils.
      cuda12 = pkgs.cudaPackages_12_9;
    in
    {

      # opengl
      hardware.graphics.enable = true;
      services.xserver.enable = lib.mkForce false;
      services.xserver.videoDrivers = [ "nvidia" ];

      hardware.nvidia = {
        modesetting.enable = true;
        powerManagement.enable = false;
        powerManagement.finegrained = false;
        open = false;
        nvidiaSettings = true;
        package = config.boot.kernelPackages.nvidiaPackages.legacy_580;
      };

      boot.initrd.kernelModules = [ "nvidia" ];
      boot.extraModulePackages = [ config.hardware.nvidia.package ];

      # nixpkgs.config.cudaSupport = true;

      environment = {
        systemPackages = with pkgs; [
          cuda12.cudatoolkit
          libGLU
          libGL
          ncurses5
          nvtopPackages.nvidia
          # Le pilote 595 (alias `linuxPackages.nvidia_x11` depuis 26.11) ne
          # supporte plus Pascal : rester sur le paquet réellement chargé.
          config.hardware.nvidia.package
        ];

        sessionVariables = {
          LD_LIBRARY_PATH = [ "${config.hardware.nvidia.package}/lib" ];
          CUDA_PATH = "${cuda12.cudatoolkit}";
        };
      };

    };
}
