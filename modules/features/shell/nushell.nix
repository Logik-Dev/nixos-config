{
  flake.modules.homeManager.common = {
    programs.nushell = {
      enable = true;
      shellAliases = {
        # `ls` and `grep` are deliberately absent: the structured builtins
        # (`ls | where size > 100mb`) beat the eza/rg aliases. That is why
        # programs.eza.enableNushellIntegration is off, and why `ls`/`lsa`/
        # `grep` live in programs.fish.shellAliases: home-manager bridges
        # home.shellAliases into nushell too.
        ll = "eza -1 -l --icons=auto --group-directories-first";
        la = "eza -1 -l --icons=auto --group-directories-first -a";
        lt = "eza --tree --icons=auto --group-directories-first";
      };
    };
  };
}
