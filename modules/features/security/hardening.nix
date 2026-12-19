{
  flake.modules.nixos.hardening = {
    # Wheel keeps password-protected sudo: several network-facing services and
    # agents run as logikdev (wheel), so a blanket NOPASSWD grants them root.
    # Interactive sudo as logikdev authenticates with the forwarded Secretive
    # key (Touch ID, see networking/ssh.nix) or the account password.
    security.sudo.wheelNeedsPassword = true;

    # NOPASSWD belongs to the dedicated CI deploy account only (the GitHub
    # runner `hyper` service runs as github-deploy, never as logikdev). It is
    # deliberately a separate account so a compromised logikdev service cannot
    # reuse the deployment privilege. logikdev keeps only two exact,
    # root-owned systemctl actions that do not grant arbitrary privileges.
    security.sudo.extraRules = [
      {
        users = [ "github-deploy" ];
        commands = [
          {
            command = "ALL";
            options = [ "NOPASSWD" ];
          }
        ];
      }
      {
        users = [ "logikdev" ];
        commands = [
          # sudoers matche la chaîne d'arguments exacte : le suffixe
          # `.service` fait partie de la commande autorisée.
          {
            command = "/run/current-system/sw/bin/systemctl restart opencode-remote.service";
            options = [ "NOPASSWD" ];
          }
          {
            command = "/run/current-system/sw/bin/systemctl start --no-block musique-prepare.service";
            options = [ "NOPASSWD" ];
          }
        ];
      }
    ];

    users.users.root.hashedPassword = "!";

    # Compressed RAM swap as an OOM safety net, not a performance tweak: hyper
    # has 62 GB RAM and no disk swap, so a memory spike (Immich ML, a runaway
    # Postgres query, restic holding cache) would hit the OOM killer with no
    # overflow valve. A small zstd zram device gives the kernel somewhere to
    # push cold anon pages — fast, no SSD wear. Kept modest (25%): with this
    # much RAM a large device would only ever sit idle.
    zramSwap = {
      enable = true;
      algorithm = "zstd";
      memoryPercent = 25;
    };
  };

  flake.modules.darwin.common = {
    security.pam.services.sudo_local.touchIdAuth = true;

    # Per-application exceptions (ollama from the nix store, syncthing) cannot
    # be declared by nix-darwin and must be re-added manually after a reinstall
    # with `socketfilterfw --add <binary>` (see ~/Homelab/corpus/archive/audit-2026-09.md, P0-7).
    networking.applicationFirewall = {
      enable = true;
      allowSigned = true;
      allowSignedApp = true;
    };
  };
}
