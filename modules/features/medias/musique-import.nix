{ inputs, ... }:
{
  flake.modules.nixos.musique-import =
    {
      config,
      lib,
      pkgs,
      ...
    }:
    let
      beet = import ./lib/_beet-classique.nix { inherit pkgs; };
      vpnCfg = config.vpn.airvpn;
      slskdCfg = config.services.slskd;
      downloads = slskdCfg.settings.directories.downloads;
      incomplete = slskdCfg.settings.directories.incomplete;
      queue = "/mnt/storage/medias/downloads/musique-a-importer";
      sources = "/mnt/storage/medias/downloads/musique-sources";
      torrentDir = "/mnt/storage/medias/downloads/classique";
      settle = "15";
      homelabTools = inputs.self.packages.${pkgs.stdenv.hostPlatform.system}.homelab-tools;
      # musique-prepare (B1, tranche 2/3) : passes slskd/torrents/auto-import
      # et notification de transition vivent dans un script nu testable
      # (`lib/musique-prepare.nu`), plus dans des chaînes Nix. Le gating et
      # tous les chemins passent par l'environnement de l'unité, avec les
      # valeurs de production par défaut dans le script.
      musiquePrepare = pkgs.writers.writeNuBin "musique-prepare" {
        makeWrapperArgs = [
          "--prefix"
          "PATH"
          ":"
          (lib.makeBinPath [
            pkgs.coreutils
            pkgs.findutils
            pkgs.unflac
            pkgs.util-linux
          ])
        ];
      } (builtins.readFile ./lib/musique-prepare.nu);
      # Config Navidrome régénérée à l'identique (même générateur que le
      # module) : le scan complet en CLI de `musique corriger` (M16) a besoin
      # du configfile du store, et `PurgeMissing=full` ne s'applique qu'à un
      # scan `-f`.
      navidromeConfig =
        (pkgs.formats.json { }).generate "navidrome.json"
          config.services.navidrome.settings;

      # API qBittorrent : `musique add` et les torrents de `liste` n'existent
      # que si le secret (QBT_USER/QBT_PASS) est déployé. Les `if` Nix sont
      # paresseux : sans le secret, la sélection d'attribut n'est jamais évaluée.
      hasMusiqueSecret = builtins.hasAttr "musique.env" config.age.secrets;
      musiqueSecretPath = if hasMusiqueSecret then config.age.secrets."musique.env".path else "";
      # Surcharger `age.secrets."musique.env"` en testant `config.age.secrets`
      # serait une récursion infinie (l'attribut que ce module définit sert à
      # décider de sa propre définition). On sonde donc la source de
      # l'auto-découverte (`secrets.nix`), qui est exactement ce fichier.
      musiqueSecretFile = "${config.secrets.hostsSecretsDir}/${config.networking.hostName}/musique.env.age";
      # Adresse du netns (M11), jamais `10.200.0.2:8090` en dur : le port vient
      # de la config réelle de qBittorrent, l'IP de la veth.
      qbtBase = "http://${config.vpn.airvpn.netns.namespaceAddress}:${toString config.services.qbittorrent.webuiPort}";

      # CLI `musique-import` (B1, tranche 3/3) : le script nu porte liste,
      # add, corriger et les imports interactifs. Le wrapper fixe les chemins
      # et l'outillage ; le secret n'est posé que s'il est déployé (add et la
      # section torrents de liste disparaissent sinon, comme dans le bash).
      musiqueImport = pkgs.writers.writeNuBin "musique-import" {
        makeWrapperArgs = [
          "--prefix"
          "PATH"
          ":"
          (lib.makeBinPath [
            pkgs.coreutils
            pkgs.findutils
            pkgs.fzf
            pkgs.gnugrep
            pkgs.systemd
            pkgs.util-linux
          ])
          "--set"
          "MUSIQUE_QUEUE"
          queue
          "--set"
          "MUSIQUE_SOURCES"
          sources
          "--set"
          "MUSIQUE_TORRENT_DIR"
          torrentDir
          "--set"
          "MUSIQUE_BEET"
          "${beet.package}/bin/beet-classique"
          "--set"
          "MUSIQUE_BEET_LOCK"
          beet.lock
          "--set"
          "MUSIQUE_BEET_DIR"
          beet.directory
          "--set"
          "MUSIQUE_BEET_LOG"
          beet.log
          "--set"
          "MUSIQUE_NAVIDROME"
          "${config.services.navidrome.package}/bin/navidrome"
          "--set"
          "MUSIQUE_NAVIDROME_CONFIG"
          (toString navidromeConfig)
          "--set"
          "MUSIQUE_NAVIDROME_DATAFOLDER"
          "/var/lib/navidrome"
        ]
        ++ lib.optionals hasMusiqueSecret [
          "--set"
          "MUSIQUE_QBT_BASE"
          qbtBase
          "--set"
          "MUSIQUE_SECRET"
          musiqueSecretPath
        ];
      } (builtins.readFile ./lib/musique-import.nu);

    in
    {
      options.musique.autoImport = lib.mkOption {
        type = lib.types.bool;
        default = false; # activer après mesure du taux de match (cf. §2.3 du plan)
        description = ''
          Import full auto des albums préparés (sans `musique` interactif).
          Désactivé par défaut : l'autotag beets s'apparie mal sur le classique,
          un match fort erroné doit être annulé à la main (cf. AGENTS.md).
        '';
      };

      # Gate : le VPN, pas slskd (I9). La passe torrents classique et
      # `musique-import` existent sans slskd ; seul le parcours slskd reste
      # conditionné à `slskdCfg.enable` (env `MUSIQUE_SLSKD`).
      config = lib.mkIf vpnCfg.enable {
        # `musique-import` tourne sous le compte SSH logikdev : seul lui doit
        # pouvoir lire le secret (QBT_USER/QBT_PASS).
        age.secrets."musique.env" = lib.mkIf (builtins.pathExists musiqueSecretFile) {
          owner = "logikdev";
          mode = "0400";
        };

        users.users.beets = {
          isSystemUser = true;
          group = "media";
          # beets 2.13 (confuse) crée `~/.config` au bootstrap de la config, même
          # pour `beet --version`. Avec le home système par défaut (`/var/empty`)
          # sous `ProtectSystem=strict`, chaque passe échouait avant l'import
          # (`OSError: Read-only file system`) en restant comptée « à corriger »,
          # sans alerte. `StateDirectory=musique` crée ce dossier et le rend
          # inscriptible (couvre aussi `~/.cache`).
          home = "/var/lib/musique";
        };

        systemd.tmpfiles.rules = [
          "d ${queue} 2775 logikdev media - -"
          # Champ Age AVANT Argument : `d <path> <mode> <user> <group> <age> <arg>`.
          # L'original image+.cue n'est jamais rm par le pipeline : il est purgé
          # ici, à 14 j, quand le split a été validé (et l'import fait).
          "d ${sources} 2775 logikdev media 14d -"
          # Cible de la catégorie qBittorrent `classique` : AutoTMM est off,
          # c'est le savepath posé par `musique add` qui décide (P24).
          "d ${torrentDir} 2775 logikdev media - -"
          # Bibliothèque beets : doit exister pour être ouverte en ReadWritePaths
          # par `musique-prepare` (et pour le MusicFolder de Navidrome).
          "d ${beet.directory} 2775 logikdev media - -"
        ];

        systemd.services.musique-prepare = {
          description = "Découpe et met en file les téléchargements terminés (slskd, torrents classique)";
          unitConfig.RequiresMountsFor = [
            "/mnt/storage"
            "/mnt/ultra"
          ];
          serviceConfig = {
            Type = "oneshot";
            User = "beets";
            UMask = "0002";
            StateDirectory = "musique";
            # Un opéra de 40 pistes = replaygain ffmpeg + fetchart (si autoImport) :
            # borne haute explicite pour qu'un ffmpeg coincé ne fige pas le timer.
            TimeoutStartSec = "6h";
            Nice = 10;
            IOSchedulingClass = "idle";
            # Découpe d'un fichier venu d'un inconnu : jamais sous le compte sudo de l'humain.
            NoNewPrivileges = true;
            ProtectSystem = "strict";
            ProtectHome = true;
            PrivateTmp = true;
            # ProtectSystem=strict rend tout RO : réouvrir les seuls dossiers
            # écrits (StateDirectory ajoute /var/lib/musique). `downloads` n'est
            # touché que par la passe slskd (mv vers musique-sources) ; la passe
            # torrents ne fait que lire l'arbre seedé (copie, jamais mv).
            ReadWritePaths = [
              queue
              sources
              beet.stateDir
              "/var/log/beets-classique"
              # Le spool ntfy est un drop-box 1733 : sans cette entrée,
              # ProtectSystem=strict transforme une alerte « en attente » en
              # MESSAGE PERDU (même idiome que gmail-cleanup).
              "-/var/lib/ntfy-spool"
            ]
            # `beet import -m` écrit la bibliothèque : sans cette entrée,
            # ProtectSystem=strict la garde en lecture seule (échec à chaque
            # passe, fichiers jamais déplacés).
            ++ lib.optional config.musique.autoImport beet.directory
            ++ lib.optionals slskdCfg.enable [ downloads ];
          }
          // lib.optionalAttrs hasMusiqueSecret {
            # Le compte beets ne peut pas lire le secret (owner logikdev 0400) :
            # systemd (root) le lit et l'expose à $CREDENTIALS_DIRECTORY.
            LoadCredential = "musique.env:${musiqueSecretPath}";
          };
          # Gating et chemins viennent d'ici (le script nu garde les mêmes
          # valeurs en défaut) ; les passes conditionnelles ne sont activées
          # que si leur prérequis est déployé.
          environment = {
            MUSIQUE_QUEUE = queue;
            MUSIQUE_SOURCES = sources;
            MUSIQUE_TORRENT_DIR = torrentDir;
            MUSIQUE_STATE = "/var/lib/musique";
            MUSIQUE_BEET = "${beet.package}/bin/beet-classique";
            MUSIQUE_BEET_LOCK = beet.lock;
            MUSIQUE_BEET_DIR = beet.directory;
            MUSIQUE_SETTLE_MINUTES = settle;
            MUSIQUE_NTFY = "${homelabTools}/bin/homelab-tools";
            MUSIQUE_CLICK = "https://navidrome.hyper.logikdev.fr";
          }
          // lib.optionalAttrs slskdCfg.enable {
            MUSIQUE_SLSKD = "1";
            MUSIQUE_DOWNLOADS = downloads;
            MUSIQUE_INCOMPLETE = incomplete;
          }
          // lib.optionalAttrs config.musique.autoImport {
            MUSIQUE_AUTO_IMPORT = "1";
          }
          // lib.optionalAttrs hasMusiqueSecret {
            MUSIQUE_QBT_BASE = qbtBase;
          };
          script = "${musiquePrepare}/bin/musique-prepare";
        };

        systemd.timers.musique-prepare = {
          wantedBy = [ "timers.target" ];
          timerConfig = {
            OnBootSec = "5min";
            OnUnitInactiveSec = "5min";
          };
        };

        # Reaper : host-side, jamais dans le netns. La décision (marqueur de
        # préparation, préfixe de `content_path`, symlinks cross-seed) vit
        # dans le crate (`homelab-tools classique-reaper`, testé) ; le binaire
        # joint qBittorrent par la veth, comme `add`.
        systemd.services.classique-reaper = lib.mkIf (vpnCfg.enable && hasMusiqueSecret) {
          description = "Purger les seeds classique préparés (ratio ou délai atteint)";
          unitConfig = {
            RequiresMountsFor = [ "/mnt/storage" ];
            # qBittorrent est brièvement indisponible pendant un switch ; le
            # reaper est reporté et le prochain tick le reprend. Un retry court
            # évite de laisser l'unité failed jusqu'au tick suivant.
            #
            # 12, pas 5 : systemd compte TOUS les démarrages (y compris réussis)
            # dans la fenêtre. Le timer OnUnitInactiveSec=10min en produit 6/h ;
            # avec burst 5, le 6e tick était refusé (`start-limit-hit`) et
            # déclenchait `OnFailure` alors que l'unité était saine.
            StartLimitIntervalSec = "1h";
            StartLimitBurst = 12;
          };
          after = [
            "qbittorrent.service"
            "wireguard-wg0.service"
          ];
          wants = [ "qbittorrent.service" ];
          serviceConfig = {
            Type = "oneshot";
            Restart = "on-failure";
            RestartSec = "60s";
            # Comme musique-prepare : pas de root. Le secret arrive par
            # LoadCredential (systemd le lit en root) et le marqueur est
            # lisible par beets (groupe media).
            User = "beets";
            TimeoutStartSec = "5min";
            NoNewPrivileges = true;
            ProtectSystem = "strict";
            ProtectHome = true;
            PrivateTmp = true;
            # Idem musique-prepare : la notif de purge doit pouvoir être spoolée.
            ReadWritePaths = [ "-/var/lib/ntfy-spool" ];
            LoadCredential = "musique.env:${musiqueSecretPath}";
            # Défauts visibles (`systemctl show`) et surchargeables par
            # drop-in ; les replis du bash (jours/plafond non numériques) sont
            # conservés côté binaire.
            Environment = [
              "CLASSIQUE_QBT_BASE=${qbtBase}"
              "CLASSIQUE_SEED_RATIO=2.0"
              "CLASSIQUE_SEED_DAYS=30"
              "CLASSIQUE_DRY_RUN=0"
              "CLASSIQUE_MAX_DELETIONS=5"
            ];
          };
          script = "${homelabTools}/bin/homelab-tools classique-reaper";
        };

        systemd.timers.classique-reaper = lib.mkIf (vpnCfg.enable && hasMusiqueSecret) {
          wantedBy = [ "timers.target" ];
          timerConfig = {
            OnBootSec = "10min";
            OnUnitInactiveSec = "10min";
          };
        };

        environment.systemPackages = [ musiqueImport ];

        # `classique-reaper` n'existe que si le VPN et le secret sont là : son
        # entrée notify doit porter exactement la même condition que l'unité
        # (FAC-5, review #4), sinon le nom référence une unité fantôme.
        notify.services = [
          "musique-prepare"
        ]
        ++ lib.optionals (vpnCfg.enable && hasMusiqueSecret) [ "classique-reaper" ];
      };
    };

  # Commande disponible seulement sur m4 : l'import se fait depuis le Mac,
  # jamais depuis hyper (pas de `ssh hyper` depuis hyper).
  flake.modules.homeManager.musique =
    { lib, pkgs, ... }:
    {
      home.packages = [
        (pkgs.writers.writeNuBin "musique" {
          # Pas d'openssh dans le PATH : le ssh Nix ne connaît pas l'option
          # Apple `UseKeychain` du ~/.ssh/config de m4 — on garde /usr/bin/ssh.
          makeWrapperArgs = [
            "--prefix"
            "PATH"
            ":"
            (lib.makeBinPath [ pkgs.coreutils ])
          ];
        } (builtins.readFile ./lib/musique.nu))
      ];
    };
}
