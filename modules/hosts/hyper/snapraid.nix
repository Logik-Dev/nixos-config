_:
let

  # SnapRAID returns non-zero when files change during a sync ("soft errors":
  # media downloads/imports continue while the array is being synced). The
  # array is not corrupt in that case, and failing the unit left it `failed`
  # for ~45 h after the 2026-10-30 run, with `SystemdUnitFailed` repeating
  # every 4 h. Keep io/data errors fatal, but treat soft-only as a successful
  # run with an explicit metric.
  snapraidSync =
    pkgs:
    pkgs.writeShellScript "snapraid-sync" ''
      set -u

      log="$(mktemp)"
      rc=0
      "${pkgs.snapraid}/bin/snapraid" sync 2>&1 | "${pkgs.coreutils}/bin/tee" "$log"
      rc="''${PIPESTATUS[0]}"

      num() {
        case "''${1:-}" in "" | *[!0-9]*) echo 0 ;; *) echo "$1" ;; esac
      }
      field() {
        "${pkgs.gnugrep}/bin/grep" -oE "[0-9]+ $1 errors" "$log" \
          | "${pkgs.gawk}/bin/awk" '{print $1}' \
          | "${pkgs.coreutils}/bin/tail" -1
      }

      soft="$(num "$(field soft)")"
      io="$(num "$(field io)")"
      data="$(num "$(field data)")"
      now="$("${pkgs.coreutils}/bin/date" +%s)"

      if [ "$io" -gt 0 ] || [ "$data" -gt 0 ]; then
        success=0
      elif [ "$rc" -eq 0 ] || [ "$soft" -gt 0 ]; then
        success=1
      else
        success=0
      fi

      dir=/var/lib/node-exporter-textfile
      "${pkgs.coreutils}/bin/mkdir" -p "$dir"
      tmp="$dir/.snapraid.prom.tmp"
      {
        echo "# HELP snapraid_sync_soft_errors Fichiers modifiés pendant le sync (avertissement, pas une corruption)."
        echo "# TYPE snapraid_sync_soft_errors gauge"
        echo "snapraid_sync_soft_errors $soft"
        echo "# HELP snapraid_sync_io_errors Erreurs d'E/S pendant le sync."
        echo "# TYPE snapraid_sync_io_errors gauge"
        echo "snapraid_sync_io_errors $io"
        echo "# HELP snapraid_sync_data_errors Erreurs de données pendant le sync."
        echo "# TYPE snapraid_sync_data_errors gauge"
        echo "snapraid_sync_data_errors $data"
        echo "# HELP snapraid_sync_last_run_timestamp_seconds Horodatage du dernier sync."
        echo "# TYPE snapraid_sync_last_run_timestamp_seconds gauge"
        echo "snapraid_sync_last_run_timestamp_seconds $now"
        echo "# HELP snapraid_sync_last_run_success 1 si le sync est sain (soft-only inclus), 0 sinon."
        echo "# TYPE snapraid_sync_last_run_success gauge"
        echo "snapraid_sync_last_run_success $success"
      } > "$tmp"
      "${pkgs.coreutils}/bin/mv" -f "$tmp" "$dir/snapraid.prom"

      if [ "$success" -eq 0 ]; then
        echo "snapraid-sync: échec (soft=$soft io=$io data=$data rc=$rc)" >&2
        exit 1
      fi
      if [ "$soft" -gt 0 ]; then
        echo "snapraid-sync: $soft soft error(s), array sain — succès avec avertissement" >&2
      fi
      exit 0
    '';

  flake.modules.nixos.hyper =
    { pkgs, lib, ... }:
    {

      systemd.tmpfiles.rules = [
        "d /mnt/parity1 0755 root root -"
        "d /mnt/parity2 0755 root root -"
      ];

      # The nixpkgs snapraid module creates snapraid-sync.service and
      # snapraid-scrub.service (each with its own timer) — there is no plain
      # "snapraid.service". Naming "snapraid" here only spawned a phantom
      # snapraid.service that never runs, leaving sync/scrub failures silent
      # (diverging parity with no alert). Wire OnFailure to the real units.
      notify.services = [
        "snapraid-sync"
        "snapraid-scrub"
      ];

      services.snapraid = {
        enable = true;
        sync.interval = "10:30";
        dataDisks = {
          data1 = "/mnt/medias1";
          data2 = "/mnt/medias2";
        };
        parityFiles = [
          "/mnt/parity1/snapraid.parity"
          "/mnt/parity2/snapraid.parity"
        ];
        contentFiles = [
          "/mnt/local/.snapraid.content"
          "/mnt/ultra/.snapraid.content"
          "/mnt/medias1/.snapraid.content"
          "/mnt/medias2/.snapraid.content"
        ];
        exclude = [
          "/lost+found/"
        ];
      };

      # Wrapper above: soft-only = success + metric, io/data = failure. It also
      # writes the textfile metric, so the unit needs write access to that dir
      # under ProtectSystem=strict.
      systemd.services.snapraid-sync = {
        path = [
          pkgs.coreutils
          pkgs.gawk
          pkgs.gnugrep
          pkgs.snapraid
        ];
        serviceConfig = {
          ExecStart = lib.mkForce "${snapraidSync pkgs}";
          ReadWritePaths = [ "/var/lib/node-exporter-textfile" ];
        };
      };
    };
in
{
  inherit flake;
}
