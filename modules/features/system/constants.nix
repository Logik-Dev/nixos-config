{ inputs, ... }:
{
  flake.modules = {
    generic.constants =
      {
        lib,
        pkgs,
        ...
      }:

      let
        homeRoot = if pkgs.stdenv.hostPlatform.isLinux then "/home" else "/Users";
      in
      {
        options.constants = lib.mkOption {
          type = lib.types.attrsOf lib.types.unspecified;
          default = { };
        };

        config.constants = {
          domain = "logikdev.fr";
          users.logikdev = {
            fullname = "Cédric Maunier";
            username = "logikdev";
            flakeDir = "${homeRoot}/logikdev/Homelab/Nixos";
            email = "logikdevfr@gmail.com";
            sshKey = "ecdsa-sha2-nistp256 AAAAE2VjZHNhLXNoYTItbmlzdHAyNTYAAAAIbmlzdHAyNTYAAABBBKu/AimR2iGXlkfsUyzMuSg/ytgeNqTAeJZNcABv6kKwDngRojJDotsXbfRUZPOnsEyi0ZlwAaAtuVv3Caj7ePY=";
            sshKeyMac = "ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIOvOpCZkkrtpmyjeYoHG9YacwW1uy4tvQ3PXjjy05CU7 logikdev@m4";
          };
          hosts.hyper = {
            lanIp = "192.168.10.100";
            tailscaleIp = "100.77.244.77";
            lanNetwork = "192.168.10.0/24";
            gateway = "192.168.10.1";
            prefixLength = 24;
            # The IoT VLAN (21) hyper bridges onto br-iot. `ip` is hyper's own
            # address there; `network` is the segment the inter-VLAN forward
            # rules and the Tailscale subnet advertisement talk about.
            iot = {
              ip = "192.168.21.241";
              network = "192.168.21.0/24";
            };
            mac = {
              management = "fc:34:97:10:ca:04";
              vms = "98:b7:85:00:8f:f2";
            };
            storageBox = {
              user = "u625917";
              host = "u625917.your-storagebox.de";
            };
          };
          hosts.m4 = {
            # Tailscale IP of the Mac, used to bind ollama on the tailnet only.
            # Authelia trusts the whole tailnet CGNAT range, so this is the only
            # place the address is needed.
            tailscaleIp = "100.76.159.66";
          };
          media.gid = 991;
        };
      };

    nixos.common.imports = [ inputs.self.modules.generic.constants ];
    darwin.common.imports = [ inputs.self.modules.generic.constants ];
    homeManager.common.imports = [ inputs.self.modules.generic.constants ];
  };
}
