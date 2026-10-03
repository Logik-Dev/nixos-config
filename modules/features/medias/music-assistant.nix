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
    notify.services = [ "music-assistant" ];
  };
}
