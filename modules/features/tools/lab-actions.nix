{
  # Phase 6 de docs/lab-doc-plan.md — allowlist des unités que l'interface
  # lab-doc a le droit de démarrer (`/actions`). L'invariante : le pouvoir de
  # l'UI est exactement cet ensemble déclaré en Nix ; ni paramètre d'unité, ni
  # endpoint générique. La règle polkit (étape 4) sera générée depuis cette
  # même option, donc UI et polkit ne peuvent pas diverger.
  flake.modules.nixos.lab-actions =
    { lib, ... }:
    {
      options.lab.actions = lib.mkOption {
        description = ''
          Unités systemd démarrables depuis l'interface lab-doc, indexées par
          nom d'action. Chaque entrée est un contrat vérifié par
          `checks.docs-coverage` : l'unité doit exister, ne pas porter
          `RefuseManualStart`, et la description (affichée dans l'UI) doit être
          non vide.
        '';
        type = lib.types.attrsOf (
          lib.types.submodule {
            options = {
              unit = lib.mkOption {
                type = lib.types.str;
                example = "restic-backups-traefik.service";
                description = "Nom complet de l'unité systemd (`<x>.service`).";
              };
              confirm = lib.mkOption {
                type = lib.types.bool;
                default = false;
                description = "Exiger une confirmation explicite dans l'UI avant de démarrer.";
              };
              description = lib.mkOption {
                type = lib.types.str;
                description = "Ce que fait l'action, affiché dans l'UI et la page du pouvoir exposé.";
              };
            };
          }
        );
        default = { };
      };
    };
}
