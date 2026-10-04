_: {
  flake.modules.nixos.lidarr-metadata =
    {
      config,
      pkgs,
      ...
    }:
    let
      dataDir = "/mnt/ultra/lidarr-metadata";

      # Portage B2 en Nushell : le binaire remplace le script bash (curl, jq et
      # sed → HTTP et JSON natifs), sans dépendance externe ni `path`.
      lidarrMetadataSwitch = pkgs.writers.writeNuBin "lidarr-metadata-switch" { } (
        builtins.readFile ./lib/lidarr-metadata-switch.nu
      );
    in
    {
      # Serveur de métadonnées auto-hébergé (dataset construit depuis les dumps
      # CC0 MusicBrainz, publication amont 2×/semaine). Réseau hôte : Lidarr le
      # joint en loopback ; le pare-feu de l'hôte garde 5001 fermé sur le LAN.
      virtualisation.oci-containers.containers.lidarr-metadata = {
        image = "ghcr.io/nc1107/lidarr-metadata-provider:latest";
        autoStart = true;
        extraOptions = [ "--network=host" ];
        volumes = [ "${dataDir}:/data" ];
        environment = {
          LMP_DATASET_URL = "https://github.com/NC1107/lidarr-metadata-provider/releases/latest/download/dataset.db";
          # Opt-in : vérifie une nouvelle version toutes les 72 h et bascule à
          # chaud (~8 Go par mise à jour, deux copies pendant le swap).
          LMP_DATASET_REFRESH = "72h";
          # Repli live MusicBrainz pour ce qui est plus récent que le dataset.
          # -contact est exigé par MusicBrainz dès que -fallback est actif.
          LMP_FALLBACK = "true";
          LMP_CONTACT = config.constants.users.logikdev.email;
        };
      };

      systemd.tmpfiles.rules = [
        # L'image tourne en uid 1000 (logikdev), comme les autres services média.
        "d ${dataDir} 2755 logikdev media - -"
      ];

      # La bascule est surveillée elle aussi : si elle échoue durablement (clé
      # API illisible, provider en échec), Lidarr **reste sur le provider
      # cloud** — exactement ce que ce module veut éviter, et sans ça rien ne le
      # dirait. Le prix est au pire une notification par démarrage, quand Lidarr
      # n'écoute pas encore au premier essai (d'où OnBootSec à 5 min).
      notify.services = [
        "podman-lidarr-metadata"
        "lidarr-metadata-switch"
      ];

      # Lidarr n'expose ni metadataSource ni writeAudioTags dans config.xml —
      # ce sont des réglages en base (IConfigService), donc aucun override
      # d'environnement n'existe. Les deux sont de l'état impératif, et c'est
      # le même appel API qui les porte.
      #
      # `writeAudioTags = allFiles` (« All files; initial import only ») +
      # `embedCoverArt` : sans ça, les fichiers importés gardent les tags du
      # torrent (ALBUMARTIST absent ou fautif → Navidrome éclate un album par
      # artiste de piste) et n'ont aucune pochette embarquée (Navidrome ne
      # télécharge jamais d'image). Corollaire assumé : l'écriture des tags se
      # fait sur le fichier hardlinké, donc le hash du torrent correspondant
      # devient invalide (Lidarr #1016) — voir P32.
      #
      # Le service ne fait AUCUNE attente : il tente une fois, échoue vite si
      # Lidarr (Type=simple : actif avant que l'API écoute) ou le provider ne
      # sont pas prêts, et le timer le relance. `RemainAfterExit` garde le
      # service actif après succès, ce qui désarme le timer : la bascule
      # idempotente ne se rejoue plus (hors reboot).
      systemd.services.lidarr-metadata-switch = {
        description = "Pin Lidarr metadata source, tag writing and cover embedding";
        after = [
          "lidarr.service"
          "podman-lidarr-metadata.service"
        ];
        unitConfig.RequiresMountsFor = [ "/mnt/ultra" ];
        serviceConfig = {
          Type = "oneshot";
          RemainAfterExit = true;
          ExecStart = "${lidarrMetadataSwitch}/bin/lidarr-metadata-switch";
        };
      };

      systemd.timers.lidarr-metadata-switch = {
        wantedBy = [ "timers.target" ];
        timerConfig = {
          OnBootSec = "5min";
          OnUnitInactiveSec = "5min";
        };
      };
    };
}
