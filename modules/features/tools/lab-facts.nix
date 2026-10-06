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
        host = config.networking.hostName;
        inherit (config) constants;
        services = config.traefik.services or { };
        nixosVersion = config.system.nixos.version;

        timers = lib.mapAttrs (_: t: {
          # timerConfig est un attrsOf sans défaut : la clé peut être absente.
          OnCalendar = t.timerConfig.OnCalendar or null;
          unit = t.wantedBy;
        }) config.systemd.timers;

        # Jamais la valeur du secret : seulement son existence et son contrat.
        secrets = lib.mapAttrs (_: s: {
          path = toString s.path;
          inherit (s) owner;
          inherit (s) mode;
          rekeyFile = if s.rekeyFile == null then null else toString s.rekeyFile;
        }) config.age.secrets;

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
}
