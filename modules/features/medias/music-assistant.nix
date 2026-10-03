_: {
  flake.modules.nixos.music-assistant = _: {
    services.music-assistant = {
      enable = true;
      providers = [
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
    };

    notify.services = [ "music-assistant" ];
  };
}
