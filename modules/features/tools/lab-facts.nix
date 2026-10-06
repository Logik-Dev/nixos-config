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
