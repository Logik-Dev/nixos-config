{ lib, ... }:
let

  # Corpus de prompts partagé entre les consommateurs qui n'ont pas la même
  # syntaxe d'injection de contexte :
  #
  #   opencode-nvim  `@this`, `@buffer`, `@diagnostics`, `@jj`…
  #   claude-code    frontmatter YAML, `$ARGUMENTS`, `!`cmd``
  #   orchestrateur  `{{repo}}`, `{{task}}`, `{{context_pack}}`
  #
  # Ce qui est réellement partageable est donc le CORPS — méthode, priorités,
  # contrat de sortie — pas l'en-tête. Les corps vivent en markdown dans
  # `bodies/`, lisibles et diffables ; chaque fonction ci-dessous y colle
  # l'en-tête attendu par un consommateur. Une seule formulation de « comment
  # relire », deux points d'entrée.
  #
  # L'orchestrateur (`multi-agent-plan/prompts/*.md`) n'est PAS encore branché
  # dessus : ses prompts portent un gabarit `{{…}}` et des marqueurs de sortie
  # (`<<<REVIEW>>>`) couverts par ses tests unitaires — migration à part.

  body = name: lib.removeSuffix "\n" (builtins.readFile (./bodies + "/${name}.md"));

  # opencode-nvim : `select.prompts.<nom>` est une chaîne plate. Le suffixe
  # pilote l'envoi (`api/prompt.lua`) :
  #   ""     soumis immédiatement
  #   " "    injecté dans le prompt du TUI, pas soumis — à compléter
  #   "..."  ouvre `ask()` pré-rempli — à éditer avant envoi
  #
  # `agent` préfixe une mention de sous-agent. Ce n'est pas redondant avec le
  # `--agent editor` du `server.start` : la découverte préfère un serveur déjà
  # ouvert, donc un opencode lancé dans un terminal est joint tel quel, avec son
  # agent et ses permissions. Le préfixe est le seul garde-fou qui tienne dans
  # tous les cas.
  forOpencode =
    {
      name,
      ctx,
      agent ? null,
      suffix ? "",
    }:
    lib.concatStringsSep "\n\n" (
      lib.optional (agent != null) "@${agent}"
      ++ [
        ctx
        (body name)
      ]
    )
    + suffix;

  # claude-code : une commande est un markdown à frontmatter, déposé dans
  # `~/.claude/commands/<nom>.md`. `ctx` peut contenir des `!`cmd``, évalués à
  # l'invocation — le contexte est frais, pas figé au build.
  forClaude =
    {
      name,
      description,
      ctx ? "",
      allowedTools ? [ ],
      argumentHint ? null,
    }:
    lib.concatStringsSep "\n" (
      [
        "---"
        "description: ${description}"
      ]
      ++ lib.optional (argumentHint != null) "argument-hint: ${argumentHint}"
      ++ lib.optional (allowedTools != [ ]) "allowed-tools: ${lib.concatStringsSep ", " allowedTools}"
      ++ [ "---" ]
      ++ lib.optional (ctx != "") "\n${ctx}"
      ++ [ "\n${body name}" ]
    );

  flake.lib.prompts = {
    inherit body forOpencode forClaude;
  };

in
{
  inherit flake;
}
