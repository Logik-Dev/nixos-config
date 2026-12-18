_: {
  # Déclencheur hebdomadaire de l'audit architecture sur GitHub : un timer
  # systemd sur hyper (même famille que kaneo-relay-poll) appelle
  # `gh workflow run architecture-audit.yml --ref main` sur hyper-pr, qui
  # n'exécute qu'un job à la fois. Le PAT dédié (fine-grained
  # Logik-Dev/nixos-config, Actions: read/write + Metadata: read) est un
  # secret agenix lu par systemd via LoadCredential, jamais exposé en
  # argument ni dans les journaux. Le secret et le timer n'existent qu'une
  # fois le fichier .age créé (cf. runbook corpus architecture-audit.md).
  flake.modules.nixos.architecture-audit =
    {
      config,
      lib,
      pkgs,
      ...
    }:
    let
      secretName = "github-architecture-audit-trigger-token";
      hasSecret = builtins.pathExists ../../../secrets/hosts/hyper/${secretName}.age;
      trigger = pkgs.writeShellScript "architecture-audit-trigger" ''
        set -eu
        export GH_TOKEN="$(<"$CREDENTIALS_DIRECTORY/${secretName}")"
        exec ${pkgs.gh}/bin/gh workflow run architecture-audit.yml \
          --repo Logik-Dev/nixos-config --ref main
      '';
    in
    {
      age.secrets.${secretName} = lib.mkIf hasSecret {
        owner = "logikdev";
        mode = "0400";
      };

      systemd.services.architecture-audit-trigger = lib.mkIf hasSecret {
        description = "Déclenche l'audit architecture hebdomadaire sur GitHub";
        after = [ "network-online.target" ];
        wants = [ "network-online.target" ];
        environment = {
          HOME = "/home/logikdev";
        };
        serviceConfig = {
          Type = "oneshot";
          User = "logikdev";
          Group = "users";
          LoadCredential = "${secretName}:${config.age.secrets.${secretName}.path}";
          ExecStart = trigger;
          TimeoutStartSec = "5min";
        };
      };

      systemd.timers.architecture-audit-trigger = lib.mkIf hasSecret {
        description = "Timer hebdomadaire de l'audit architecture (dimanche 04:00)";
        wantedBy = [ "timers.target" ];
        timerConfig = {
          OnCalendar = "Sun 04:00";
          RandomizedDelaySec = "30min";
          Persistent = true;
        };
      };
    };
}
