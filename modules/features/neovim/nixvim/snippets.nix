_:
let

  flake.modules.generic.nixvim.imports = [ snippets ];

  # Snippets au format VSCode dans de vrais fichiers JSON (même parti pris que
  # `files.nix` pour le Lua) : un `<filetype>.json` par langage, le nom du
  # fichier donne le filetype.
  #
  # `search_paths` est indispensable ici : par défaut blink ne regarde que
  # `stdpath('config')/snippets`, c'est-à-dire `~/.config/nvim`, que la config
  # nixvim garde volontairement hors du runtimepath. On pointe donc le dossier
  # du dépôt, copié dans le store.
  snippets = _: {
    plugins.blink-cmp.settings.sources.providers.snippets.opts.search_paths = [
      "${./snippets}"
    ];
  };

in
{
  inherit flake;
}
