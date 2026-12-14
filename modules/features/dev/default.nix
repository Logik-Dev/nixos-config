{ inputs, ... }:
{

  flake.modules.homeManager.dev.imports = with inputs.self.modules.homeManager; [
    agent-skills
    dev-direnv
    git
    github
    opencode
    superpowers
  ];
}
