_: {
  flake.modules.nixos.bindery =
    { config, pkgs, ... }:
    let
      # Bindery's image is distroless and cannot switch users, so the UID must
      # be set at runtime (--user) and match the host owner of /config and the
      # media libraries. logikdev is uid 1000; media is gid 991.
      uid = 1000;
      gid = config.constants.media.gid;
    in
    {
      virtualisation.oci-containers.containers.bindery = {
        image = "ghcr.io/vavallee/bindery:latest";
        autoStart = true;
        extraOptions = [
          # host network: Bindery reaches Prowlarr (9696) and qBittorrent
          # (8090) on loopback. The NixOS firewall blocks external access to
          # 8787; Traefik proxies it from localhost.
          "--network=host"
          "--user=${toString uid}:${toString gid}"
          # Group-writable library/download files (matches _media-service).
          "--umask=0002"
        ];
        environment = {
          BINDERY_DATA_DIR = "/config";
          # Paths are host-identical: downloads and libraries are subpaths of a
          # single mount (see volumes). Bindery's importer hardlinks when the
          # completed download and the library share a filesystem *inside the
          # container*; separate bind mounts get different device IDs even when
          # they point at the same host fs, which would force a copy (double
          # disk, no torrent seeding). Matching the host paths also avoids any
          # download-client path remap (qBittorrent reports host paths).
          BINDERY_LIBRARY_DIR = "/mnt/storage/medias/books";
          BINDERY_AUDIOBOOK_DIR = "/mnt/storage/medias/audiobooks";
          BINDERY_DOWNLOAD_DIR = "/mnt/storage/medias/downloads";
          # Sanity checks (assert only, no user switching).
          BINDERY_PUID = toString uid;
          BINDERY_PGID = toString gid;
          # Prowlarr runs on loopback: indexer-provided download links point at
          # 127.0.0.1 and are rejected by the SSRF guard unless allowed.
          BINDERY_DOWNLOAD_ALLOW_LOOPBACK = "1";
          BINDERY_LOG_LEVEL = "info";
          # Ignored by the current image; upstream added it to stop creating
          # 0750 library folders (inherit = parent setgid + --umask=0002).
          BINDERY_DIR_MODE = "inherit";
        };
        volumes = [
          "/mnt/ultra/bindery:/config"
          # One mount for downloads + both libraries so hardlinks work.
          "/mnt/storage/medias:/mnt/storage/medias"
        ];
      };

      systemd.tmpfiles.rules = [
        "d /mnt/ultra/bindery 2755 logikdev media - -"
      ];

      # Bindery creates import folders with 0750 (its MoveDirCtx/CopyDirCtx
      # default), ignoring --umask, so ABS (group media) cannot write
      # metadata.json/cover.jpg next to imported files. Normalize the library
      # trees to group-writable dirs/files; the timer catches every new import.
      systemd.services.bindery-library-perms = {
        description = "Make Bindery library files group-writable for media services";
        after = [ "podman-bindery.service" ];
        requires = [ "podman-bindery.service" ];
        wantedBy = [ "multi-user.target" ];
        unitConfig.RequiresMountsFor = [ "/mnt/storage" ];
        serviceConfig.Type = "oneshot";
        script = ''
          # Bindery writes a throwaway .bindery-write-check-* in each root;
          # a race with it must not fail the pass (the next timer run retries).
          ${pkgs.findutils}/bin/find -ignore_readdir_race /mnt/storage/medias/books /mnt/storage/medias/audiobooks -type d -exec ${pkgs.coreutils}/bin/chmod g+ws {} + 2>/dev/null || true
          ${pkgs.findutils}/bin/find -ignore_readdir_race /mnt/storage/medias/books /mnt/storage/medias/audiobooks -type f -exec ${pkgs.coreutils}/bin/chmod g+w {} + 2>/dev/null || true
        '';
      };

      systemd.timers.bindery-library-perms = {
        wantedBy = [ "timers.target" ];
        timerConfig = {
          OnBootSec = "5min";
          OnUnitActiveSec = "15min";
        };
      };

      # The timer above is only a backstop: Bindery triggers an ABS scan as
      # soon as it finishes an import, long before the next 15-minute pass.
      # Chmod new entries as they appear so the scan can already write its
      # metadata/cover files (an EACCES there crashed ABS once).
      systemd.services.bindery-library-perms-watch = {
        description = "Fix permissions of new Bindery library entries";
        after = [ "podman-bindery.service" ];
        requires = [ "podman-bindery.service" ];
        wantedBy = [ "multi-user.target" ];
        unitConfig.RequiresMountsFor = [ "/mnt/storage" ];
        serviceConfig = {
          Restart = "always";
          RestartSec = "5s";
        };
        script = ''
          ${pkgs.inotify-tools}/bin/inotifywait -m -r -q \
            -e create -e moved_to --format '%w%f' \
            /mnt/storage/medias/books /mnt/storage/medias/audiobooks |
          while IFS= read -r path; do
            if [ -d "$path" ]; then
              ${pkgs.coreutils}/bin/chmod g+ws "$path" 2>/dev/null || true
            elif [ -f "$path" ]; then
              ${pkgs.coreutils}/bin/chmod g+w "$path" 2>/dev/null || true
            fi
          done
        '';
      };

      traefik.services.bindery = {
        port = 8787;
        # Web UI only (no native client) → forward-auth is fine.
        enableAuthelia = true;
        category = "Médias";
        icon = "di:bindery";
        title = "Bindery";
        doc = {
          path = "services.md";
          anchor = "services-exposes";
        };
        health = {
          unit = "podman-bindery.service";
        };
      };

      notify.services = [
        "podman-bindery"
        "bindery-library-perms"
        "bindery-library-perms-watch"
      ];

      backups.sources.bindery = {
        paths = [ "/mnt/ultra/bindery" ];
        # SQLite DB lives in /config: stop the container for a consistent copy.
        serviceName = "podman-bindery";
      };
    };
}
