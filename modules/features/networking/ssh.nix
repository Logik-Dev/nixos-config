_:
let

  flake.modules.darwin.common = {
    # m4 is never accessed over SSH: keep Remote Login off (it listened on all
    # interfaces with password auth as the only working method — no keys were
    # ever provisioned). Outgoing SSH client config lives in homeManager below.
    services.openssh.enable = false;
  };

  flake.modules.homeManager.common =
    {
      config,
      lib,
      pkgs,
      ...
    }:
    let
      secretiveAgent = "${config.home.homeDirectory}/Library/Containers/com.maxgoedjen.Secretive.SecretAgent/Data/socket.ssh";
      secretiveForward = {
        # Ne forwarder que l'agent Secretive (clé Secure Enclave, Touch ID
        # à chaque signature), pas l'agent SSH complet de m4. Pas de
        # multiplexage : le socket forwardé doit mourir avec la session.
        ForwardAgent = secretiveAgent;
        ControlMaster = "no";
        ControlPath = "none";
        ControlPersist = "no";
      };
    in
    lib.mkMerge [
      {
        programs.ssh = {
          enable = true;
          enableDefaultConfig = false;
          settings = {
            h.HostName = config.constants.hosts.hyper.lanIp;
            ogms.HostName = "46.62.144.160";
          };
        };
      }
      (lib.mkIf pkgs.stdenv.hostPlatform.isDarwin {
        home.file.".ssh/controlmasters/.keep".text = "";
        programs.ssh.settings = {
          "*" = {
            #identityAgent = "/Users/logikdev/Library/Containers/com.maxgoedjen.Secretive.SecretAgent/Data/socket.ssh";
            AddKeysToAgent = "yes";
            UseKeychain = "yes";
            ControlMaster = "auto";
            ControlPersist = "60m";
            ControlPath = "${config.home.homeDirectory}/.ssh/controlmasters/%r@%h:%p";

          };
          # Même méthode en LAN (h) et via Tailscale (hyper / MagicDNS /
          # IP tailnet) ; h garde le RemoteCommand zellij.
          h = secretiveForward // {
            HostName = config.constants.hosts.hyper.lanIp;
            RequestTTY = "yes";
            RemoteCommand = "zellij attach ssh || zellij -s ssh";
          };
          hyper = secretiveForward;
          "hyper.bream-toad.ts.net" = secretiveForward;
          "${config.constants.hosts.hyper.tailscaleIp}" = secretiveForward;
        };
      })
    ];

  flake.modules.nixos.common =
    { lib, ... }:
    {
      security.pam.sshAgentAuth.enable = true;
      # sudo accepte uniquement la clé Secure Enclave de m4 (Secretive), qui
      # exige Touch ID à chaque signature. Les clés SSH habituelles restent
      # valables pour sshd seulement.
      security.pam.services.sudo.sshAgentAuth = true;
      security.pam.sshAgentAuth.authorizedKeysFiles = [ "/etc/ssh/sudo_authorized_keys" ];
      environment.etc."ssh/sudo_authorized_keys".text = builtins.readFile ../../../secrets/m4.pub;
      services.openssh = {
        enable = lib.mkDefault true;
        settings.PermitRootLogin = "no";
        settings.PasswordAuthentication = false;
        # With UsePAM yes, keyboard-interactive still accepted the account
        # password even though PasswordAuthentication was off. Key-only.
        settings.KbdInteractiveAuthentication = false;
      };

      # Accounts follow the repo exactly: no passwd/useradd/usermod drift.
      # Passwords are declarative (hashedPasswordFile from agenix); to change
      # one, update the secret and rekey.
      users.mutableUsers = false;
    };

in
{
  inherit flake;
}
