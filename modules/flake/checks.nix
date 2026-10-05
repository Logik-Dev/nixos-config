{ inputs, lib, ... }:
{
  # `nix flake check` only evaluated the treefmt check, never the host
  # configurations — a broken module only surfaced at deploy time. These
  # checks force the module system to evaluate each host (via its toplevel
  # drvPath) without *building* the full system, so eval errors are caught
  # locally and on any future CI while staying cheap.
  perSystem =
    { pkgs, system, ... }:
    let
      nixosHosts = lib.optionals (system == "x86_64-linux") [
        "hyper"
        "sonicmaster"
      ];
      darwinHosts = lib.optionals (system == "aarch64-darwin") [ "m4" ];

      mkEvalCheck =
        name: config:
        pkgs.runCommand "${name}-eval" { } ''
          # unsafeDiscardStringContext keeps the store path out of the
          # derivation's inputs: the config is *evaluated* (catches errors)
          # without dragging the whole system into the build.
          echo ${builtins.unsafeDiscardStringContext config.system.build.toplevel.drvPath} > $out
        '';

      mkChecks =
        hosts: configs:
        lib.listToAttrs (map (h: lib.nameValuePair "${h}-eval" (mkEvalCheck h configs.${h}.config)) hosts);

      # Les `.nu` ne sont pas compilés par le build : sans ce check, une faute
      # de syntaxe n'échouait qu'à l'exécution dans une unité systemd sur
      # hyper (cf. `docs/nixvim-sur-m4-plan.md` §05). Le script de métriques
      # est en plus testé sur son contrat (golden `.prom`, échec restic → 0).
      nuFiles = lib.filter (lib.hasSuffix ".nu") (lib.filesystem.listFilesRecursive ../../modules);

      nuCheck =
        pkgs.runCommand "nu-check"
          {
            nativeBuildInputs = [ pkgs.nushell ];
          }
          ''
            export HOME=$TMPDIR
            fail=0
            for f in ${lib.concatMapStringsSep " " (f: lib.escapeShellArg (toString f)) nuFiles}; do
              if ! nu --no-config-file --commands "nu-check --debug $f"; then
                echo "nu-check: échec pour $f" >&2
                fail=1
              fi
            done
            [ "$fail" = 0 ]
            touch $out
          '';

      resticMetrics = ../../modules/features/monitoring/lib/restic-metrics.nu;
      resticMetricsGolden = ../../modules/features/monitoring/lib/restic-metrics.golden.prom;

      fakeRestic = pkgs.writeShellScript "fake-restic" ''
        if [ -n "$FAKE_RESTIC_FAIL" ]; then
          exit 1
        fi
        case "$*" in
          *"snapshots --json"*) printf '[{"id":"a"},{"id":"b"},{"id":"c"}]\n' ;;
          *"stats --json"*) printf '{"total_size":123456789}\n' ;;
          *) exit 1 ;;
        esac
      '';

      fakeDate = pkgs.writeShellScript "fake-date" "echo 1700000000";

      resticMetricsGoldenCheck =
        pkgs.runCommand "restic-metrics-golden"
          {
            nativeBuildInputs = [
              pkgs.coreutils
              pkgs.nushell
            ];
          }
          ''
            export HOME=$TMPDIR
            mkdir -p bin out
            ln -s ${fakeRestic} bin/restic
            ln -s ${fakeDate} bin/date
            export PATH=$PWD/bin:$PATH
            export RESTIC_METRICS_DIR=$PWD/out

            # Cas nominal : le `.prom` produit doit correspondre au golden
            # (horodatage figé par le faux `date`).
            nu --no-config-file ${resticMetrics} demo usb /tmp/fake-repo
            diff -u ${resticMetricsGolden} out/restic-demo-usb.prom

            # Contrat : une erreur de restic n'est pas une erreur du script —
            # les compteurs retombent à 0, seule l'écriture peut échouer.
            FAKE_RESTIC_FAIL=1 nu --no-config-file ${resticMetrics} demo fail /tmp/fake-repo
            grep -q 'restic_snapshots_total{repository="demo-fail"} 0$' out/restic-demo-fail.prom
            grep -q 'restic_backup_size_total{repository="demo-fail"} 0$' out/restic-demo-fail.prom

            touch $out
          '';
    in
    {
      checks =
        mkChecks nixosHosts inputs.self.nixosConfigurations
        // mkChecks darwinHosts inputs.self.darwinConfigurations
        // {
          nu-check = nuCheck;
          restic-metrics-golden = resticMetricsGoldenCheck;
        };
    };
}
