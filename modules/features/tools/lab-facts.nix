{ inputs, ... }:
let
  # Rattaché à chaque fait : de quel état du flake ils proviennent.
  flakeRev = inputs.self.dirtyRev or inputs.self.rev or null;

  # Jamais la valeur d'un secret : seulement son existence et son contrat.
  mkSecrets =
    lib: secrets:
    lib.mapAttrs (_: s: {
      path = toString s.path;
      inherit (s) owner;
      inherit (s) mode;
      rekeyFile = if s.rekeyFile == null then null else toString s.rekeyFile;
    }) secrets;
in
{
  # lab-facts — sérialise un sous-ensemble *curé* du config dans
  # /etc/homelab/facts.json, consommé par lab-doc (et n'importe quel outil :
  # jq, un préprocesseur mdBook…). Deux règles non négociables :
  #  - jamais le config entier (environment.etc se référencerait lui-même) ;
  #  - jamais la *valeur* d'un secret, seulement son contrat (chemin, owner…).
  # Le module doit rester défensif : sonicmaster n'importe pas `traefik`.
  flake.modules.nixos.lab-facts =
    {
      config,
      lib,
      ...
    }:
    let
      backupSources = config.backups.sources or { };
      backupPaths = lib.concatMap (source: source.paths) (lib.attrValues backupSources);

      # Couverture : `full` si un path de source est ancêtre OU égal, `partial`
      # si seule une sous-partie est couverte, `none` sinon.
      classify =
        path:
        let
          full = lib.any (root: path == root || lib.hasPrefix "${root}/" path) backupPaths;
          partial = lib.any (root: lib.hasPrefix "${path}/" root) backupPaths;
        in
        if full then
          "full"
        else if partial then
          "partial"
        else
          "none";

      stateDirNames = lib.concatMap (
        unitName:
        let
          raw = config.systemd.services.${unitName}.serviceConfig.StateDirectory or null;
          names =
            if raw == null then
              [ ]
            else if builtins.isList raw then
              raw
            else
              lib.splitString " " raw;
        in
        map (name: {
          inherit unitName name;
        }) (builtins.filter (name: name != "" && !(lib.hasInfix "%" name)) names)
      ) (builtins.attrNames config.systemd.services);

      # Un même StateDirectory peut être partagé par plusieurs unités : on
      # regroupe par chemin, et `/var/lib/<x>` ≡ `/var/lib/private/<x>`
      # (DynamicUser, leçon P0-2).
      stateDirByPath = lib.foldl' (
        acc: entry: acc // { ${entry.name} = (acc.${entry.name} or [ ]) ++ [ entry.unitName ]; }
      ) { } stateDirNames;

      stateDirStatus =
        name:
        let
          public = classify "/var/lib/${name}";
          private = classify "/var/lib/private/${name}";
        in
        if public == "full" || private == "full" then
          "full"
        else if public == "partial" || private == "partial" then
          "partial"
        else
          "none";
    in
    {
      environment.etc."homelab/facts.json".text = builtins.toJSON {
        schema = 1;
        inherit flakeRev;
        host = config.networking.hostName;
        inherit (config) constants;
        services = config.traefik.services or { };
        nixosVersion = config.system.nixos.version;

        timers = lib.mapAttrs (_: t: {
          # timerConfig est un attrsOf sans défaut : la clé peut être absente.
          OnCalendar = t.timerConfig.OnCalendar or null;
          unit = t.wantedBy;
        }) config.systemd.timers;

        # Règles Prometheus aplaties (JSON → objets), pour les pages d'alerte
        # de lab-doc. Vide sur les hôtes sans Prometheus.
        alerts = lib.concatMap (
          chunk:
          let
            doc = builtins.fromJSON chunk;
          in
          lib.concatMap (g: g.rules or [ ]) (doc.groups or [ ])
        ) (config.services.prometheus.rules or [ ]);

        secrets = mkSecrets lib config.age.secrets;

        mounts = map (f: {
          inherit (f) mountPoint;
          device = toString f.device;
          inherit (f) fsType;
        }) (lib.attrValues config.fileSystems);

        firewall = {
          inherit (config.networking.firewall) allowedTCPPorts allowedUDPPorts;
        };

        # Couverture de sauvegarde (phase 5, item 22) : mounts + StateDirectory
        # croisés avec les `paths` restic ; le genre de trou qu'on découvre le
        # jour de la restauration.
        backupCoverage = {
          sources = lib.mapAttrs (_: source: source.paths) backupSources;
          stateDirs = lib.mapAttrsToList (name: units: {
            path = "/var/lib/${name}";
            inherit units;
            status = stateDirStatus name;
          }) stateDirByPath;
          mounts = map (fs: {
            inherit (fs) mountPoint;
            status = classify fs.mountPoint;
          }) (lib.attrValues config.fileSystems);
        };

        # Topologie pour le graphe mermaid (phase 5, item 21).
        vpn = lib.optionalAttrs (config.vpn.airvpn.enable or false) {
          namespace = config.vpn.airvpn.netns.name;
          address = config.vpn.airvpn.netns.namespaceAddress;
          services = config.vpn.airvpn.netns.services;
        };

        postgresql = {
          port = config.services.postgresql.port or 5432;
          databases = config.services.postgresql.ensureDatabases or [ ];
        };

        # Pouvoir exposé par l'UI (phase 6) : l'allowlist déclarée en Nix, rien
        # d'autre. Absent sur les hôtes sans `lab-actions` (sonicmaster, m4).
        actions = lib.mapAttrs (_: a: {
          inherit (a) unit confirm description;
        }) (config.lab.actions or { });
      };
    };

  # Sous-ensemble macOS : pas de systemd, traefik, fileSystems ni firewall ;
  # les agents launchd et les casks homebrew en tiennent lieu.
  flake.modules.darwin.lab-facts =
    {
      config,
      lib,
      ...
    }:
    let
      # EnvironmentVariables volontairement omises : elles peuvent contenir
      # des secrets (jamais leur valeur dans facts.json). `launchd.agents`
      # n'a pas d'option `enable` ; les clés de serviceConfig valent null
      # tant qu'elles ne sont pas posées (submodule launchd).
      mkAgent =
        a:
        let
          sc = a.serviceConfig;
          get = d: n: if sc.${n} or null == null then d else sc.${n};
        in
        {
          programArguments = get [ ] "ProgramArguments";
          runAtLoad = get false "RunAtLoad";
          keepAlive = get false "KeepAlive";
          script = if a.script == "" then null else a.script;
        };
    in
    {
      environment.etc."homelab/facts.json".text = builtins.toJSON {
        schema = 1;
        inherit flakeRev;
        host = config.networking.hostName;
        inherit (config) constants;
        nixVersion = config.nix.package.version;

        launchd = {
          system = lib.mapAttrs (_: mkAgent) config.launchd.agents;
          user = lib.mapAttrs (_: mkAgent) config.launchd.user.agents;
        };

        homebrew = {
          casks = map (c: c.name) config.homebrew.casks;
          brews = map (b: b.name) config.homebrew.brews;
        };

        secrets = mkSecrets lib config.age.secrets;
      };
    };
}
