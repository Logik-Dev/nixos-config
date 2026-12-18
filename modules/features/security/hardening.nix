{
  flake.modules.nixos.hardening = {
    # Wheel keeps password-protected sudo: several network-facing services and
    # agents run as logikdev (wheel), so a blanket NOPASSWD grants them root.
    # Only the non-interactive commands actually required by deployment and
    # the backup-timer guard are whitelisted, for logikdev only.
    security.sudo.wheelNeedsPassword = true;

    security.sudo.extraRules = [
      {
        users = [ "logikdev" ];
        commands = [
          # Non-interactive deployment on hyper (homelab-deploy / `nh os switch`
          # and the CI deploy runner).
          {
            command = "/home/logikdev/.nix-profile/bin/homelab-deploy";
            options = [ "NOPASSWD" ];
          }
          {
            command = "/home/logikdev/.nix-profile/bin/nh";
            options = [ "NOPASSWD" ];
          }
          {
            command = "/run/current-system/sw/bin/nix-env -p /nix/var/nix/profiles/system --set /nix/store/*";
            options = [ "NOPASSWD" ];
          }
          {
            command = "/nix/store/*/bin/switch-to-configuration switch";
            options = [ "NOPASSWD" ];
          }
          {
            command = "/nix/store/*/bin/switch-to-configuration test";
            options = [ "NOPASSWD" ];
          }
          # Backup/drill timer guard used by scripts/ci-deploy-hyper.sh.
          {
            command = "/run/current-system/sw/bin/systemctl list-units --type=timer --state=active --full --plain --no-legend --no-pager restic-backups-*.timer pgbackrest-*.timer restic-verify.timer postgres-restore-drill.timer";
            options = [ "NOPASSWD" ];
          }
          {
            command = "/run/current-system/sw/bin/systemctl list-units --type=service --state=running\\,activating --full --plain --no-legend --no-pager restic-backups-*.service pgbackrest-*.service restic-verify.service postgres-restore-drill.service";
            options = [ "NOPASSWD" ];
          }
          {
            command = "/run/current-system/sw/bin/systemctl start restic-backups-*.timer";
            options = [ "NOPASSWD" ];
          }
          {
            command = "/run/current-system/sw/bin/systemctl stop restic-backups-*.timer";
            options = [ "NOPASSWD" ];
          }
          {
            command = "/run/current-system/sw/bin/systemctl start pgbackrest-*.timer";
            options = [ "NOPASSWD" ];
          }
          {
            command = "/run/current-system/sw/bin/systemctl stop pgbackrest-*.timer";
            options = [ "NOPASSWD" ];
          }
          {
            command = "/run/current-system/sw/bin/systemctl start restic-verify.timer";
            options = [ "NOPASSWD" ];
          }
          {
            command = "/run/current-system/sw/bin/systemctl stop restic-verify.timer";
            options = [ "NOPASSWD" ];
          }
          {
            command = "/run/current-system/sw/bin/systemctl start postgres-restore-drill.timer";
            options = [ "NOPASSWD" ];
          }
          {
            command = "/run/current-system/sw/bin/systemctl stop postgres-restore-drill.timer";
            options = [ "NOPASSWD" ];
          }
          {
            command = "/run/current-system/sw/bin/systemctl start --no-block musique-prepare.service";
            options = [ "NOPASSWD" ];
          }
          {
            command = "/run/current-system/sw/bin/systemctl restart opencode-remote.service";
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
