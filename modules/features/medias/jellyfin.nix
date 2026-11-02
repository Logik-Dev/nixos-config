{
  flake.modules.nixos.jellyfin =
    {
      config,
      lib,
      pkgs,
      ...
    }:
    {
      imports = [ (import ./lib/_media-service.nix { app = "jellyfin"; }) ];

      traefik.services.jellyfin = {
        port = 8096;
        category = "Médias";
        icon = "di:jellyfin";
        doc = {
          path = "services.md";
          anchor = "services-exposes";
        };
        health = {
          unit = "jellyfin.service";
        };
        # No Authelia on purpose: Jellyfin native clients (apps, TVs) need
        # direct access; the service has its own user system.
      };
      users.users.jellyfin.extraGroups = [
        "video"
        "render"
      ];

      services.jellyfin = {
        enable = true;
        dataDir = "/mnt/ultra/jellyfin";
      };

      # Le plugin Webhook (état dans
      # /mnt/ultra/jellyfin/plugins/configurations/Jellyfin.Plugin.Webhook.xml)
      # doit viser http://127.0.0.1:8765/sync, pas le vhost public : Authelia
      # répond 401 au POST et le plugin logue un échec à chaque ItemAdded.
      # Le token x-rankoder-token reste vérifié par rankoder, et le fichier est
      # sauvegardé par restic (source jellyfin).

      hardware.graphics = {
        extraPackages = with pkgs; [
          libva-vdpau-driver
          nvidia-vaapi-driver
        ];
      };

      systemd.services.jellyfin = {
        environment = {
          LD_LIBRARY_PATH = "/run/opengl-driver/lib";
        };
        # Le module nixpkgs laisse 15 s. Un job trickplay ffmpeg peut durer
        # plus longtemps : systemd SIGKILLait Jellyfin (2026-10-11), puis la
        # base SQLite était corrompue (`no such table: __EFMigrationsHistory`)
        # et le service bouclait en core-dump. Laisser l'arrêt se terminer.
        serviceConfig.TimeoutStopSec = lib.mkForce "5min";
      };

      notify.services = [ "jellyfin" ];

      backups.sources.jellyfin = {
        paths = [ config.services.jellyfin.dataDir ];
        # Logs and regenerable cache/transcode data — not worth shipping.
        #
        # metadata/ is only partly regenerable, so it is split deliberately:
        # People (2.3 GB of actor headshots) and Studio are pure provider
        # caches, re-fetched on demand. metadata/library (338 MB) is NOT
        # excluded — it holds the per-item images and .nfo, which is where a
        # manual metadata edit would live.
        exclude = [
          "${config.services.jellyfin.dataDir}/log"
          "${config.services.jellyfin.dataDir}/cache"
          "${config.services.jellyfin.dataDir}/transcodes"
          "${config.services.jellyfin.dataDir}/metadata/People"
          "${config.services.jellyfin.dataDir}/metadata/Studio"
        ];
      };
    };
}
