{
  # Phase 6 de docs/lab-doc-plan.md — allowlist des unités que l'interface
  # lab-doc a le droit de démarrer (`/actions`). L'invariante : le pouvoir de
  # l'UI est exactement cet ensemble déclaré en Nix ; ni paramètre d'unité, ni
  # endpoint générique.
  flake.modules.nixos.lab-actions =
    { config, lib, ... }:
    let
      units = lib.concatMapStringsSep ", " (action: "\"${action.unit}\"") (
        lib.attrValues config.lab.actions
      );
    in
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

      config = lib.mkIf (config.lab.actions != { }) {
        # La règle polkit est générée depuis cette allowlist : même source que
        # l'UI, donc même pouvoir — ni plus ni moins. « logikdev » est
        # l'utilisateur du service lab-doc (`lab-doc.nix`).
        security.polkit.enable = true;
        security.polkit.extraConfig = ''
          // Généré depuis `lab.actions` (phase 6, docs/lab-doc-plan.md) :
          // autorise l'utilisateur de lab-doc à démarrer *uniquement* ces
          // unités. Toute nouvelle action passe par cette liste, en git.
          polkit.addRule(function(action, subject) {
            if (action.id == "org.freedesktop.systemd1.manage-units" &&
                subject.user == "logikdev" &&
                action.lookup("verb") == "start" &&
                [${units}].indexOf(action.lookup("unit")) >= 0) {
              return polkit.Result.YES;
            }
          });
        '';
      };
    };
}
