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

      # --- docs-coverage ---------------------------------------------------
      # La dérive devient une erreur de build (phase 3 de docs/lab-doc-plan.md).
      # Pur eval : lit les configs hôtes et l'arbre docs/ (jamais un toplevel),
      # et vit dans les deux systèmes (checks.x86_64-linux *et*
      # checks.aarch64-darwin) car `nix flake check` sur m4 n'évalue que m4.
      docsDir = ../../docs;
      docsPrefix = toString docsDir;

      mdFiles = lib.filter (lib.hasSuffix ".md") (lib.filesystem.listFilesRecursive docsDir);
      mdRel = map (f: lib.removePrefix "${docsPrefix}/" (toString f)) mdFiles;
      readDoc = rel: builtins.readFile (docsDir + "/${rel}");
      docsTexts = lib.genAttrs mdRel readDoc;

      stripAnchor = t: builtins.head (lib.splitString "#" t);

      # `builtins.split` ne digère pas les échappements `]`/`(` en ERE :
      # extraction par découpage sur `](`.
      linkTargets =
        text:
        builtins.filter (t: t != "") (
          map (chunk: builtins.head (lib.splitString ")" chunk)) (lib.tail (lib.splitString "](" text))
        );

      summaryTargets = map stripAnchor (linkTargets (readDoc "SUMMARY.md"));
      summaryMissing = builtins.filter (t: !(builtins.pathExists (docsDir + "/${t}"))) summaryTargets;
      summaryUnlisted = builtins.filter (
        rel: rel != "SUMMARY.md" && !(lib.elem rel summaryTargets)
      ) mdRel;

      resolveLink =
        from: target:
        let
          parts = lib.splitString "/" "${builtins.dirOf from}/${target}";
          step =
            acc: p:
            if p == "" || p == "." then
              acc
            else if p == ".." then
              (if acc == [ ] then [ ".." ] else lib.init acc)
            else
              acc ++ [ p ];
        in
        builtins.concatStringsSep "/" (lib.foldl' step [ ] parts);

      relativeLinks =
        text:
        map stripAnchor (
          builtins.filter (
            t:
            !(lib.hasPrefix "#" t)
            && !(lib.hasPrefix "http://" t)
            && !(lib.hasPrefix "https://" t)
            && !(lib.hasPrefix "mailto:" t)
          ) (linkTargets text)
        );

      brokenLinks = lib.concatMap (
        rel:
        map (t: "${rel} -> ${t}") (
          builtins.filter (t: !(builtins.pathExists (docsDir + "/${resolveLink rel t}"))) (
            relativeLinks docsTexts.${rel}
          )
        )
      ) mdRel;

      hyperConfig = inputs.self.nixosConfigurations.hyper.config;
      services = hyperConfig.traefik.services;

      # Endgame du grep : chaque service déclare explicitement sa doc
      # (`traefik.services.<x>.doc`), et le chemin + l'ancre `{#id}` doivent
      # exister réellement dans docs/.
      serviceNames = builtins.attrNames services;
      servicesWithoutDoc = builtins.filter (k: services.${k}.doc == null) serviceNames;
      servicesWithBadDoc = lib.concatMap (
        k:
        let
          doc = services.${k}.doc;
        in
        if doc == null then
          [ ]
        else
          lib.optional (
            !(builtins.pathExists (docsDir + "/${doc.path}"))
          ) "traefik.services.${k} : doc.path '${doc.path}' introuvable dans docs/"
          ++ lib.optional (
            builtins.pathExists (docsDir + "/${doc.path}")
            && !(lib.hasInfix "{#${doc.anchor}}" (readDoc doc.path))
          ) "traefik.services.${k} : ancre '{#${doc.anchor}}' absente de docs/${doc.path}"
      ) serviceNames;

      # Phase 4 : chaque service déclare l'unité qui le porte, et l'unité
      # doit exister dans le système (les faits la portent pour lab-doc).
      servicesWithoutHealth = builtins.filter (k: services.${k}.health == null) serviceNames;
      servicesWithBadHealth = lib.concatMap (
        k:
        let
          health = services.${k}.health;
        in
        if health == null then
          [ ]
        else
          lib.optional (
            !(lib.hasAttr (lib.removeSuffix ".service" health.unit) hyperConfig.systemd.services)
          ) "traefik.services.${k} : health.unit '${health.unit}' ne correspond à aucune unité systemd"
      ) serviceNames;

      # Phase 6 : `lab.actions` est le pouvoir de l'UI lab-doc. Le check
      # garantit que chaque entrée pointe une unité réelle et démarrable
      # manuellement — ni unité inexistante, ni unité que systemd refuse de
      # démarrer (`RefuseManualStart`), sur laquelle l'UI ne pourrait rien.
      labActions = hyperConfig.lab.actions;
      actionGaps = lib.concatMap (
        name:
        let
          action = labActions.${name};
          serviceName = lib.removeSuffix ".service" action.unit;
          isService = lib.hasSuffix ".service" action.unit;
          hasService = lib.hasAttr serviceName hyperConfig.systemd.services;
          refusesManualStart =
            lib.attrByPath [ serviceName "unitConfig" "RefuseManualStart" ] false hyperConfig.systemd.services
            || lib.attrByPath [
              serviceName
              "serviceConfig"
              "RefuseManualStart"
            ] false hyperConfig.systemd.services;
        in
        lib.optional (
          builtins.match "[A-Za-z0-9_-]+" name == null
        ) "lab.actions.${name} : nom invalide (attendu [A-Za-z0-9_-]+)"
        ++ lib.optional (
          !isService
        ) "lab.actions.${name} : l'unité '${action.unit}' doit être un service (suffixe .service)"
        ++ lib.optional (
          isService && !hasService
        ) "lab.actions.${name} : unité '${action.unit}' absente de config.systemd.services"
        ++ lib.optional (
          action.description == ""
        ) "lab.actions.${name} : description vide (affichée dans l'UI)"
        ++ lib.optional refusesManualStart "lab.actions.${name} : '${action.unit}' porte RefuseManualStart (démarrage manuel refusé)"
      ) (builtins.attrNames labActions);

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

      # Registre des ports réservés (documentation-plan + glance/grafana) :
      # tout changement doit être conscient.
      reservedPorts = {
        dns = 3000; # mdBook local m4
        grafana = 3002;
        home = 3004; # glance
        docs = 3005; # mdBook hyper
        lab = 3010; # lab-doc (phase 2)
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

      # L'inventaire des secrets est désormais **dérivé** (page /secrets de
      # lab-doc : chemin, owner, mode, consommateurs, rekey) : la règle
      # « mentionné dans docs/ » de la phase 3 n'a plus d'objet (même bascule
      # que le `doc` explicite pour les services).

      parsedRules = lib.concatMap (
        chunk:
        let
          doc = builtins.fromJSON chunk;
        in
        lib.concatMap (g: g.rules or [ ]) (doc.groups or [ ])
      ) hyperConfig.services.prometheus.rules;
      # Chaque règle doit porter le runbook lab-doc dérivé de son nom
      # (`prometheus-alerts.nix` le pose automatiquement ; ce check attrape
      # une règle ajoutée hors de ce chemin).
      labAlertsBase = "https://lab.${hyperConfig.networking.hostName}.${hyperConfig.constants.domain}/alerts/";
      rulesWithoutRunbook = lib.unique (
        map (r: r.alert) (
          builtins.filter (r: !(lib.hasPrefix labAlertsBase (r.annotations.runbook_url or ""))) parsedRules
        )
      );

      optionNamespaces = [
        "traefik"
        "musique"
        "gmail-cleanup"
        "backups"
        "notify"
        "vpn"
        "lab"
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

      docsGaps = {
        summary =
          map (t: "SUMMARY.md référence un fichier absent : ${t}") summaryMissing
          ++ map (r: "fichier absent du SUMMARY.md : docs/${r}") summaryUnlisted;
        links = map (l: "lien cassé : ${l}") brokenLinks;
        services =
          map (s: "traefik.services.${s} sans doc (option doc absente)") servicesWithoutDoc
          ++ servicesWithBadDoc
          ++ map (s: "traefik.services.${s} sans health.unit") servicesWithoutHealth
          ++ servicesWithBadHealth;
        ports = map (p: "port dupliqué : ${p}") duplicatePorts ++ reservedPortGaps;
        options = map (o: "option maison sans description : ${o}") emptyOptionDescriptions;
        runbooks = map (a: "règle Prometheus sans runbook lab-doc : ${a}") rulesWithoutRunbook;
        actions = actionGaps;
      };

      strictCategories = [
        "summary"
        "links"
        "services"
        "ports"
        "options"
        "runbooks"
        "actions"
      ];
      warnCategories = [ ];
      mkGapLines = cats: lib.concatMap (c: map (g: "[${c}] ${g}") docsGaps.${c}) cats;
      strictGaps = mkGapLines strictCategories;
      warnGaps = mkGapLines warnCategories;

      docsCoverage =
        pkgs.runCommand "docs-coverage"
          {
            passAsFile = [
              "strictGapLines"
              "warnGapLines"
            ];
            strictGapLines = lib.concatStringsSep "\n" strictGaps;
            warnGapLines = lib.concatStringsSep "\n" warnGaps;
          }
          ''
            {
              echo "docs-coverage — ${toString (lib.length strictGaps)} écart(s) bloquant(s), ${toString (lib.length warnGaps)} avertissement(s) connu(s)"
              echo
              echo "== Bloquants"
              cat "$strictGapLinesPath"
              echo
              echo "== Avertissements (mode permissif, cf. docs/lab-doc-plan.md phase 3)"
              cat "$warnGapLinesPath"
            } | tee $out
            if [ -s "$strictGapLinesPath" ]; then
              echo "docs-coverage: écart(s) bloquant(s) — la doc dérive du config" >&2
              exit 1
            fi
            if [ -s "$warnGapLinesPath" ]; then
              echo "docs-coverage: avertissements ci-dessus (non bloquants pour l'instant)" >&2
            fi
          '';
    in
    {
      checks =
        mkChecks nixosHosts inputs.self.nixosConfigurations
        // mkChecks darwinHosts inputs.self.darwinConfigurations
        // {
          nu-check = nuCheck;
          restic-metrics-golden = resticMetricsGoldenCheck;
          docs-coverage = docsCoverage;
        };
    };
}
