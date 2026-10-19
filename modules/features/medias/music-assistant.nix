_: {
  flake.modules.nixos.music-assistant = _: {
    services.music-assistant = {
      enable = true;
      providers = [
        "radiobrowser"
        "sonos"
        "opensubsonic"
        "spotify"
        "spotify_connect"
      ];
    };
    traefik.services.music-assistant = {
      port = 8095;
      host = "127.0.0.1";
      enableAuthelia = false; # auth propre MA, comme HA/Jellyfin/Navidrome
      category = "Médias";
      icon = "di:music-assistant";
      doc = {
        path = "music-home.md";
        anchor = "music-assistant";
      };
      health = {
        unit = "music-assistant.service";
      };
    };

    # Ouverture **scopée à `br-iot`**, volontairement pas via
    # `services.music-assistant.openFirewall` qui ouvrirait ces ports sur
    # toutes les interfaces. Les Sonos vivent sur le VLAN IoT et tirent
    # eux-mêmes les URL de flux de MA (§3.2 d du dossier HA), donc loopback
    # seul ne suffit pas. Cette ouverture vient **après** l'auth propre de MA
    # et la route Traefik : aucun vhost ni UI non authentifiée n'est exposé en
    # plus, seuls ces ports le sont.
    networking.firewall.interfaces."br-iot" = {
      # mDNS (5353) et SSDP (1900) sont du multicast : les réponses n'arrivent
      # pas sur le tuple de la requête, donc le suivi de connexion ne les
      # rattrape pas et le pare-feu les jette. Sans ces deux ports, MA émet ses
      # requêtes de découverte et n'entend jamais les Sonos.
      #
      # ⚠️ Piège identique à HA (`home-assistant.nix:55-59`) : MA choisit son
      # adaptateur mDNS d'après la route par défaut, donc il se liera à
      # `management` (le LAN) et n'entendra rien du VLAN IoT. Le bind se règle
      # dans l'UI, pas en nix.
      allowedUDPPorts = [
        5353 # mDNS / zeroconf
        1900 # SSDP / UPnP
      ];

      allowedTCPPorts = [
        8095 # médias/pochettes servis aux enceintes + callback d'événements UPnP du provider Sonos
        8097 # serveur de flux (IP publiée — Streams → Published IP = 192.168.21.241)
      ];
    };

    notify.services = [ "music-assistant" ];

    # MA garde tout son état en SQLite : `manageService` (défaut) arrête puis
    # redémarre le service autour du snapshot, pour une copie cohérente — à
    # l'inverse de `home-assistant` (`manageService = false`), dont
    # l'historique a migré vers Postgres.
    backups.sources.music-assistant = {
      # DynamicUser + StateDirectory : `/var/lib/music-assistant` n'est qu'un
      # symlink, il faut viser le répertoire réel (`/var/lib/private/...`, cf.
      # P0-2), sinon restic n'archive que le lien.
      #
      # `paths` alimente aussi `RequiresMountsFor` (storage/restic.nix:101) :
      # inoffensif pour un chemin de la racine, mais c'est cette dépendance qui
      # fait échouer franchement les sources sous `/mnt/*` quand un montage
      # `nofail` manque.
      paths = [ "/var/lib/private/music-assistant" ];
      exclude = [
        "cache"
        "*.log"
      ];
    };
  };
}
