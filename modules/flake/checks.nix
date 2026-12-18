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
      # hyper (cf. contexte corpus du projet). Le script de métriques
      # est en plus testé sur son contrat (golden `.prom`, échec restic → 0).
      nuCheck =
        pkgs.runCommand "nu-check"
          {
            nativeBuildInputs = [
              pkgs.nushell
              pkgs.findutils
            ];
            # Le source est un *path* (entrée réelle de la dérivation). La
            # liste calculée à l'éval (`escapeShellArg (toString f)`) perdait
            # le contexte : la dérivation ne déclarait aucune entrée .nu et
            # échouait en « File not found » dès qu'on la construisait — le
            # `--no-build` ne le voyait pas. Même périmètre (arbre git).
            nuSrc = ../../modules;
          }
          ''
            export HOME=$TMPDIR
            fail=0
            while IFS= read -r f; do
              if ! nu --no-config-file --commands "nu-check --debug $f"; then
                echo "nu-check: échec pour $f" >&2
                fail=1
              fi
            done < <(find "$nuSrc" -type f -name '*.nu')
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

      # --- n8n-workflows ---------------------------------------------------
      # Les workflows n8n sont la source de vérité du repo (importés au
      # démarrage par le preStart) : intégrité JSON (ids uniques, cibles des
      # `wires` existantes, `jsCode` compilable) + contrat du script de sync
      # (garde sans owner, import/publication, capture, échec d'import fatal)
      # vérifié avec des stubs `n8n`/`psql` (doc via corpus).
      # Tests Python du socle d'audit sécurité (validation, empreinte,
      # dédup, parseurs gitleaks/zizmor/osv).
      auditFindingsTests =
        pkgs.runCommand "audit-findings-tests"
          {
            nativeBuildInputs = [
              pkgs.python3
              pkgs.bash
              pkgs.git
            ];
            scriptsSrc = ../../scripts;
            workflowSrc = ../../.github/workflows/security-fix.yml;
          }
          ''
            cp -r "$scriptsSrc" scripts
            mkdir -p .github/workflows
            cp "$workflowSrc" .github/workflows/security-fix.yml
            python3 -m unittest discover -s scripts/tests -v
            touch $out
          '';

      n8nDir = ../../modules/features/home/n8n;
      n8nWorkflowsDir = n8nDir + "/workflows";

      n8nWorkflowsCheck =
        pkgs.runCommand "n8n-workflows"
          {
            nativeBuildInputs = [
              pkgs.coreutils
              pkgs.gnugrep
              pkgs.jq
              pkgs.nodejs
            ];
          }
          ''
            set -eu
            export HOME=$TMPDIR
            fail=0
            dir=${n8nWorkflowsDir}

            # 1. Intégrité des workflows versionnés.
            ids="$TMPDIR/ids"
            : > "$ids"
            for f in "$dir"/*.json; do
              [ -e "$f" ] || continue
              if ! jq -e . "$f" > /dev/null; then
                echo "JSON invalide : $f" >&2
                fail=1
                continue
              fi
              id=$(jq -r '.id // empty' "$f")
              [ -n "$id" ] || { echo "id manquant : $f" >&2; fail=1; }
              [ -n "$(jq -r '.name // empty' "$f")" ] || { echo "name manquant : $f" >&2; fail=1; }
              echo "$id" >> "$ids"

              jq -r '.nodes[].name' "$f" | sort -u > "$TMPDIR/declared"
              jq -r '[.. | objects | select(has("node")) | .node] | unique | .[]' "$f" > "$TMPDIR/wired"
              while IFS= read -r target; do
                [ -n "$target" ] || continue
                grep -qxF "$target" "$TMPDIR/declared" || {
                  echo "wire vers un nœud inexistant dans $f : $target" >&2
                  fail=1
                }
              done < "$TMPDIR/wired"

              for b64 in $(jq -r '.nodes[] | select(.type == "n8n-nodes-base.code") | (.parameters.jsCode // empty) | @base64' "$f"); do
                printf '%s' "$b64" | base64 -d > "$TMPDIR/code.js"
                node -e 'try { new (Object.getPrototypeOf(async function(){}).constructor)(require("fs").readFileSync(process.argv[1], "utf8")); } catch (e) { console.error(e.message); process.exit(1); }' "$TMPDIR/code.js" || {
                  echo "jsCode invalide dans $f" >&2
                  fail=1
                }
              done
            done

            if [ -s "$ids" ]; then
              dups=$(sort "$ids" | uniq -d)
              [ -z "$dups" ] || { echo "ids dupliqués : $dups" >&2; fail=1; }
            fi

            # 2. Contrat du script de sync (stubs n8n/psql).
            mkdir -p "$TMPDIR/bin" "$TMPDIR/state" "$TMPDIR/wf"
            cat > "$TMPDIR/bin/n8n" <<'STUB'
            #!/bin/sh
            echo "$*" >> "$N8N_CALLS"
            case "$*" in
              *import:workflow*) [ "''${N8N_FAIL_IMPORT:-0}" = "1" ] && exit 1 ;;
            esac
            exit 0
            STUB
            cat > "$TMPDIR/bin/psql" <<'STUB'
            #!/bin/sh
            case "''${PSQL_OWNERS:-1}" in
              1) echo 1 ;;
              0) echo 0 ;;
              *) exit 1 ;;
            esac
            STUB
            chmod +x "$TMPDIR/bin/n8n" "$TMPDIR/bin/psql"
            export N8N_BIN="$TMPDIR/bin/n8n"
            export N8N_PSQL_BIN="$TMPDIR/bin/psql"
            export N8N_WORKFLOWS_DIR="$TMPDIR/wf"
            export N8N_USER_FOLDER="$TMPDIR/state"
            export N8N_CALLS="$TMPDIR/calls"
            export N8N_PUBLISHED_IDS="wf-one wf-two"
            sync=${n8nDir}/sync.sh

            # 2a. Sonde en échec : exit 0, aucune commande n8n.
            : > "$N8N_CALLS"
            PSQL_OWNERS=fail bash "$sync"
            [ ! -s "$N8N_CALLS" ] || { echo "sync : psql KO mais commandes n8n lancées" >&2; fail=1; }

            # 2b. Aucun owner : exit 0, aucune commande.
            : > "$N8N_CALLS"
            PSQL_OWNERS=0 bash "$sync"
            [ ! -s "$N8N_CALLS" ] || { echo "sync : sans owner, commandes n8n lancées" >&2; fail=1; }

            # 2c. Nominal : import en premier puis publication des IDs.
            : > "$N8N_CALLS"
            PSQL_OWNERS=1 bash "$sync"
            [ "$(head -1 "$N8N_CALLS")" = "import:workflow --separate --input=$TMPDIR/wf" ] || {
              echo "sync : l'import n'est pas la première commande" >&2
              fail=1
            }
            grep -q "^publish:workflow --id=wf-one$" "$N8N_CALLS" || {
              echo "sync : publication wf-one manquante" >&2
              fail=1
            }
            grep -q "^publish:workflow --id=wf-two$" "$N8N_CALLS" || {
              echo "sync : publication wf-two manquante" >&2
              fail=1
            }

            # 2d. Échec d'import = fatal (fail-closed).
            if PSQL_OWNERS=1 N8N_FAIL_IMPORT=1 bash "$sync"; then
              echo "sync : un échec d'import n'a pas fait échouer le script" >&2
              fail=1
            fi

            # 2e. Capture : export avant import, flag consommé.
            : > "$N8N_CALLS"
            touch "$N8N_USER_FOLDER/.export-request"
            PSQL_OWNERS=1 bash "$sync"
            grep -q "^export:workflow --backup --output=$N8N_USER_FOLDER/workflows-export$" "$N8N_CALLS" || {
              echo "sync : capture absente" >&2
              fail=1
            }
            [ ! -e "$N8N_USER_FOLDER/.export-request" ] || {
              echo "sync : flag de capture non consommé" >&2
              fail=1
            }

            [ "$fail" = 0 ]
            touch $out
          '';

      # --- config-coverage -------------------------------------------------
      # Invariants de configuration NixOS (ports et descriptions d'options) :
      # pur eval, sans dépendance à la documentation publiée.
      hyperConfig = inputs.self.nixosConfigurations.hyper.config;
      services = hyperConfig.traefik.services;

      servicePorts = builtins.filter (x: x.port != null) (
        lib.mapAttrsToList (k: v: {
          name = k;
          inherit (v) port;
        }) services
      );
      portsToNames = lib.foldl' (
        acc: x: acc // { ${toString x.port} = (acc.${toString x.port} or [ ]) ++ [ x.name ]; }
      ) { } servicePorts;
      duplicatePorts = lib.mapAttrsToList (p: names: "${p} : ${lib.concatStringsSep ", " names}") (
        lib.filterAttrs (_: names: lib.length names > 1) portsToNames
      );

      # Registre des ports réservés (glance/grafana/docs) : tout changement
      # doit être conscient.
      reservedPorts = {
        dns = 3000;
        grafana = 3002;
        home = 3004; # glance
        docs = 3005; # MkDocs hyper
      };
      reservedPortGaps =
        lib.concatMap (
          k:
          if !(lib.hasAttr k services) then
            [ "${k} : service réservé absent de traefik.services" ]
          else if services.${k}.port != reservedPorts.${k} then
            [ "${k} : port ${toString services.${k}.port} ≠ ${toString reservedPorts.${k}} (réservé)" ]
          else
            [ ]
        ) (builtins.attrNames reservedPorts)
        ++ builtins.filter (g: g != null) (
          lib.mapAttrsToList (
            k: v:
            if
              v.port != null
              && lib.elem v.port (builtins.genList (i: 3000 + i) 11)
              && !(lib.hasAttr k reservedPorts)
            then
              "${k} : port ${toString v.port} dans la plage réservée 3000-3010"
            else
              null
          ) services
        );

      optionNamespaces = [
        "traefik"
        "musique"
        "gmail-cleanup"
        "backups"
        "notify"
        "vpn"
      ];
      walkOptions =
        path: v:
        if !(builtins.isAttrs v) then
          [ ]
        else if v ? _type && v._type == "option" then
          (if (v.description or "") == "" then [ (builtins.concatStringsSep "." path) ] else [ ])
        else
          lib.concatMap (n: walkOptions (path ++ [ n ]) v.${n}) (builtins.attrNames v);
      emptyOptionDescriptions = lib.concatMap (
        ns: walkOptions [ ns ] inputs.self.nixosConfigurations.hyper.options.${ns}
      ) optionNamespaces;

      configGapLines =
        map (p: "port dupliqué : ${p}") duplicatePorts
        ++ reservedPortGaps
        ++ map (o: "option maison sans description : ${o}") emptyOptionDescriptions;

      configCoverage =
        pkgs.runCommand "config-coverage"
          {
            passAsFile = [ "gapLines" ];
            gapLines = lib.concatStringsSep "\n" configGapLines;
          }
          ''
            echo "config-coverage — ${toString (lib.length configGapLines)} écart(s) bloquant(s)"
            cat "$gapLinesPath"
            if [ -s "$gapLinesPath" ]; then
              echo "config-coverage: écart(s) bloquant(s) — invariant de configuration cassé" >&2
              exit 1
            fi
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
          audit-findings-tests = auditFindingsTests;
          n8n-workflows = n8nWorkflowsCheck;
          config-coverage = configCoverage;
        };
    };
}
