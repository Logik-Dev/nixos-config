_:
let
  metricsModule =
    {
      config,
      lib,
      pkgs,
      ...
    }:
    let
      # Portage B2 : le script bash (jq + du) devient un binaire Nushell, qui
      # garde l'écriture atomique du .prom et remonte les mêmes erreurs.
      pgbackrestMetrics = pkgs.writers.writeNuBin "pgbackrest-metrics" {
        makeWrapperArgs = [
          "--prefix"
          "PATH"
          ":"
          (lib.makeBinPath [
            pkgs.pgbackrest
            pkgs.coreutils
          ])
        ];
      } (builtins.readFile ./metrics.nu);
    in
    {
      # Daily export of the last successful full backup per repo, consumed by
      # the node-exporter textfile collector (PgbackrestBackupStale /
      # PgbackrestMetricsMissing alerts). Runs as root: the env file is
      # root-only and root can traverse the postgres-owned repo dirs. Depuis
      # pgBackRest 2.60, `info` refuse root (rc=31) : le script passe
      # `--allow-root`, licite puisque `info` ne fait que lire.
      notify.services = [ "pgbackrest-metrics" ];

      systemd.services.pgbackrest-metrics = {
        description = "Export pgBackRest last-full timestamps for Prometheus";
        startAt = "*-*-* 09:20:00";
        after = [ "network-online.target" ];
        wants = [ "network-online.target" ];
        serviceConfig = {
          Type = "oneshot";
          EnvironmentFile = config.age.secrets."pgbackrest.env".path;
          ExecStart = "${pgbackrestMetrics}/bin/pgbackrest-metrics";
        };
      };
    };
in
{
  flake.modules.nixos.pgbackrest.imports = [ metricsModule ];
}
