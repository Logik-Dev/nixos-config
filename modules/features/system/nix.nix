{ inputs, ... }:
let
  nixCommon = {
    nixpkgs.config.allowUnfree = true;
    nix = {
      optimise.automatic = true;
      nixPath = [ "nixpkgs=${inputs.nixpkgs}" ]; # used by nixd
      settings = {
        experimental-features = [
          "nix-command"
          "flakes"
          "pipe-operators"
        ];
        auto-optimise-store = true;
      };
    };
  };
in
{
  flake.modules = {
    darwin.common = {
      imports = [ nixCommon ];
      # m4 reste pilotée par logikdev (pas de services réseau résidents) ;
      # garder le comportement historique pour les déploiements distants nh.
      nix.settings.trusted-users = [
        "root"
        "@wheel"
        "logikdev"
      ];
      nix.gc.automatic = true;
    };

    nixos.common = {
      imports = [ nixCommon ];
      # Trusted users can override privileged daemon options and are
      # effectively root-equivalent. Keep only root on NixOS: logikdev (wheel)
      # runs network-facing services and agents, so it must not hold daemon
      # trust.
      #
      # `homelab-deploy hyper` from m4 does not need that trust: nh evaluates
      # the flake locally, then copies the derivation closure over ssh-ng. On
      # Nix 2.34 every path in that closure is content-addressed (.drv files as
      # text-addressed, sources as fixed-output), and the remote daemon accepts
      # content-addressed paths without a signature. Verified on hyper: a CA
      # drv/source copy succeeds as an untrusted client while an unsigned
      # non-CA path is rejected. Keep it that way: a non-CA path in a remote
      # deploy would need signing keys or a build on the target.
      nix.settings.trusted-users = [ "root" ];
      nix.gc.automatic = true;
      nix.gc.dates = "weekly";

      # A build runs up to 8 parallel jobs and used to compete with Jellyfin and
      # Postgres at strictly equal priority (nix-daemon was CPUSchedulingPolicy
      # OTHER, Nice=0). SCHED_IDLE fixes that without throttling anything: on an
      # otherwise idle machine the build still gets every core, it only ever
      # yields to a task that is actually runnable.
      nix.daemonCPUSchedPolicy = "idle";

      # IO deliberately stays in the best-effort class at its lowest priority,
      # rather than the "idle" class: nixpkgs warns that idle IO "might slow
      # down or starve crucial configuration updates during load", and a deploy
      # here is interactive — someone is waiting on `nh os switch`. The
      # asymmetry with the CPU setting costs close to nothing, because /nix
      # lives on the NVMe where the scheduler is "none" and ionice has no effect
      # at all (see system/io-scheduler.nix).
      nix.daemonIOSchedClass = "best-effort";
      nix.daemonIOSchedPriority = 7;
    };

  };
}
