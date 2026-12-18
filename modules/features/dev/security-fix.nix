_: {
  # Déclencheur quotidien de la correction automatique des constats de sécurité
  # sur GitHub : un timer systemd sur hyper appelle `gh workflow run
  # security-fix.yml --ref main` sur hyper-pr. Le PAT dédié (fine-grained
  # Logik-Dev/nixos-config, Actions: read/write + Metadata: read) est le secret
  # agenix existant github-architecture-audit-trigger-token, lu par systemd via
  # LoadCredential, jamais exposé en argument ni dans les journaux. Le secret
  # et le timer n'existent qu'une fois le fichier .age créé.
  flake.modules.nixos.security-fix =
    {
      config,
      lib,
      pkgs,
      ...
    }:
    let
      secretName = "github-architecture-audit-trigger-token";
      hasSecret = builtins.pathExists ../../../secrets/hosts/hyper/${secretName}.age;
      trigger = pkgs.writeShellScript "security-fix-trigger" ''
        set -eu
        export GH_TOKEN="$(<"$CREDENTIALS_DIRECTORY/${secretName}")"
        exec ${pkgs.gh}/bin/gh workflow run security-fix.yml \
          --repo Logik-Dev/nixos-config --ref main
      '';
    in
    {
      age.secrets.${secretName} = lib.mkIf hasSecret {
        owner = "logikdev";
        mode = "0400";
      };

      systemd.services.security-fix-trigger = lib.mkIf hasSecret {
        description = "Déclenche la correction automatique des constats de sécurité sur GitHub";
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

      systemd.timers.security-fix-trigger = lib.mkIf hasSecret {
        description = "Timer quotidien de la correction sécurité (05:00)";
        wantedBy = [ "timers.target" ];
        timerConfig = {
          OnCalendar = "*-*-* 05:00:00";
          RandomizedDelaySec = "30min";
          Persistent = true;
        };
      };
    };
}
