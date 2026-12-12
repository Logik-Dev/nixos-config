{ inputs, lib, ... }:
{
  flake.modules.homeManager.git =
    { config, ... }:
    let
      email = config.constants.users.logikdev.email;

      readPub = name: lib.removeSuffix "\n" (builtins.readFile (inputs.self + "/secrets/${name}"));

      # Vérification locale (`git log --show-signature`) : les deux clés de
      # signature (m4 + hyper) sont acceptées pour l'identité du dépôt.
      # GitHub fait sa propre vérification de son côté.
      allowedSigners = ''
        ${email} ${readPub "github-m4-signing.pub"}
        ${email} ${readPub "github-hyper-signing.pub"}
      '';
    in
    {
      programs.git = {
        enable = true;

        # Clé privée montée par agenix à l'activation, propriétaire logikdev
        # 0400. Comme m4 et hyper ont chacun la leur, le même chemin suffit.
        signing = {
          key = "/run/agenix/github-signing-key";
          signByDefault = true;
          format = "ssh";
          inherit allowedSigners;
        };

        settings = {
          user = {
            name = config.constants.users.logikdev.fullname;
            email = config.constants.users.logikdev.email;
          };
        };
      };
    };
}
