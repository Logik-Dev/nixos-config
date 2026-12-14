{
  flake.modules.homeManager.superpowers =
    { pkgs, ... }:
    let
      version = "7.1.0";

      # Épinglé comme `opencode` : la montée de version se fait en deux hashes
      # (rev du tag + hash du tree GitHub). Le plugin est du JS pur, sans
      # dépendance npm : le répertoire du store est directement chargeable par
      # OpenCode V2 (entrée `index.js` à la racine, skills dans `skills/`).
      src = pkgs.fetchFromGitHub {
        owner = "obra";
        repo = "superpowers";
        rev = "v${version}";
        hash = "sha256-uAzQlxQtuWLyT1XQqm/NOSzkT5TXpQgWLH+tUWMiXSM=";
      };

      # Un patch, volontairement bruyant en cas de dérive upstream :
      # `docs/superpowers` casse `checks.docs-coverage` (tout .md sous docs/ doit
      # figurer dans SUMMARY.md). On redirige vers `.agents/` : specs versionnées
      # et plans d'exécution, hors doc publiée.
      patched = pkgs.runCommand "superpowers-${version}" { } ''
        mkdir -p $out
        cp -r ${src}/. $out
        chmod -R u+w $out

        if ! grep -rq 'docs/superpowers' $out/skills; then
          echo "superpowers: plus aucune référence à docs/superpowers — le patch est obsolète" >&2
          exit 1
        fi
        while IFS= read -r f; do
          sed -i 's|docs/superpowers|.agents|g' "$f"
        done < <(grep -rl 'docs/superpowers' $out/skills)
      '';
    in
    {
      programs.opencode.settings.plugins = [ "${patched}" ];
    };
}
