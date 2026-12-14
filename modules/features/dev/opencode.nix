{ lib, ... }:
let
  # Bleeding-edge overlay : nixpkgs épingle opencode avec deux derivations
  # fixed-output (src + node_modules en hash récursif), donc bumper revient à
  # recalculer un hash bun install. On prend plutôt l'artefact binaire officiel
  # publié par opencode (le même que le script `curl | bash`), ce qui rend le
  # maintien trivial : version + hashes ci-dessous.
  #
  # 2.5.1 est la version qui parle l'API V2 attendue par l'app iPhone officielle
  # (et par `session import --directory`, utile pour transplanter une session).
  version = "2.5.1";

  assets = {
    aarch64-darwin = {
      file = "opencode-darwin-arm64.zip";
      hash = "sha256-8kuxfHF2qQZIJ7UJjZU1g67U34mwFDKumav+PmBo5co=";
    };
    x86_64-darwin = {
      file = "opencode-darwin-x64.zip";
      hash = "sha256-78DwhckYMMHeJskCKx4PTmIGlaZvD/TcYHCvoCNtFKI=";
    };
    x86_64-linux = {
      file = "opencode-linux-x64.tar.gz";
      hash = "sha256-RPufs95hHJjqQqH1tfwBaVIET2mvr9OSuG+Ge2QpHe8=";
    };
    aarch64-linux = {
      file = "opencode-linux-arm64.tar.gz";
      hash = "sha256-avwblTEnOBUYCCYi4ziuxT1PEfSEDZnDEj47iEXyM3I=";
    };
  };

  opencodeBin =
    pkgs:
    let
      asset =
        assets.${pkgs.stdenv.hostPlatform.system}
          or (throw "opencode: unsupported system ${pkgs.stdenv.hostPlatform.system}");
      isDarwin = pkgs.stdenv.hostPlatform.isDarwin;
      isLinux = pkgs.stdenv.hostPlatform.isLinux;
    in
    pkgs.stdenvNoCC.mkDerivation (_finalAttrs: {
      pname = "opencode";
      inherit version;

      src = pkgs.fetchurl {
        url = "https://github.com/anomalyco/opencode/releases/download/v${version}/${asset.file}";
        inherit (asset) hash;
      };

      nativeBuildInputs = [
        pkgs.makeBinaryWrapper
      ]
      ++ lib.optionals isDarwin [ pkgs.unzip ]
      # `codesign` a besoin de codesign_allocate.
      ++ lib.optionals isDarwin [ pkgs.darwin.sigtool ]
      # L'artefact Linux publié par opencode est lié dynamiquement à un
      # interpréteur générique ; sans autoPatchelf, NixOS refuse de l'exécuter
      # (« Could not start dynamically linked executable »). Le paquet nixpkgs
      # compile depuis les sources pour éviter ça ; ici on patche le binaire.
      ++ lib.optionals isLinux [ pkgs.autoPatchelfHook ];

      buildInputs = lib.optionals isLinux [
        pkgs.stdenv.cc.cc.lib
        pkgs.zlib
        pkgs.openssl
      ];

      dontConfigure = true;
      dontBuild = true;

      unpackPhase = ''
        runHook preUnpack
        mkdir -p source
        ${if isDarwin then "unzip -q \"$src\" -d source" else "tar -xzf \"$src\" -C source"}
        runHook postUnpack
      '';

      installPhase = ''
        runHook preInstall
        install -Dm755 "$NIX_BUILD_TOP/source/opencode" $out/bin/opencode
        wrapProgram $out/bin/opencode \
          --prefix PATH : ${lib.makeBinPath ([ pkgs.ripgrep ] ++ lib.optionals isDarwin [ pkgs.sysctl ])} \
          --set OPENCODE_DISABLE_AUTOUPDATE true
        runHook postInstall
      '';

      # Le wrapping invalide la signature ; on resigne l'exécutable en ad-hoc.
      # `sign` (signingUtils) renseigne CODESIGN_ALLOCATE, requis par le
      # `codesign` de sigtool.
      postInstall = lib.optionalString isDarwin ''
        source ${pkgs.darwin.signingUtils}
        sign $out/bin/.opencode-wrapped
      '';

      dontStrip = true;

      meta = {
        description = "AI coding agent built for the terminal";
        homepage = "https://github.com/anomalyco/opencode";
        changelog = "https://github.com/anomalyco/opencode/releases/tag/v${version}";
        license = lib.licenses.mit;
        mainProgram = "opencode";
        sourceProvenance = with lib.sourceTypes; [ binaryNativeCode ];
        platforms = builtins.attrNames assets;
      };
    });

  overlay = final: _prev: {
    opencode = opencodeBin final;
  };

  # Injecte l'overlay au niveau système (nixos + darwin).
  # `programs.opencode.package` récupère ainsi `pkgs.opencode` overridé.
  applyOverlay = {
    nixpkgs.overlays = [ overlay ];
  };
in
{
  # Paquet flake pour les home-manager qui n'héritent pas des paquets système
  # (`useGlobalPkgs = false`, cas de hyper). Le nom `opencode` correspond à
  # l'attribut de l'overlay : les deux pointent la même version 2.5.1.
  perSystem =
    { pkgs, ... }:
    {
      packages.opencode = opencodeBin pkgs;
    };

  flake.modules = {
    nixos.common.imports = [ applyOverlay ];
    darwin.common.imports = [ applyOverlay ];

    homeManager.opencode =
      { lib, ... }:
      {
        # Le paquet reste le défaut (`pkgs.opencode`, alimenté par l'overlay
        # v2.5.1). hyper, dont le home-manager n'utilise pas les paquets
        # système (`useGlobalPkgs = false`), surcharge avec le paquet flake
        # `opencode` (cf. hosts/hyper/home.nix).
        programs.opencode = {
          enable = true;

          settings = {
            # Modèle par défaut (build) : DeepSeek V4.1 Flash.
            # Cache-hit à $0.003/M (50x moins cher que l'input frais) =
            # imbattable pour un agent qui relit son contexte en boucle
            # (93% de cache-hit constaté). Variante "high" par défaut ;
            # passer sur "max" au cas par cas (tâche bloquante).
            model = "opencode-go/deepseek-v4.1-flash";

            # Modèle "small" (titres de session + résumés) : gratuit sur Zen.
            # Les données peuvent servir à l'amélioration du modèle — OK pour
            # des titres.
            small_model = "opencode/mimo-v2.6-flash-free";

            # Hygiène de contexte : plafonne les sorties d'outils volumineuses
            # pour limiter l'input frais (facturé 50x le cache-hit).
            tool_output = {
              max_lines = 300;
              max_bytes = 16384;
            };

            # Compaction auto : évite les sessions à plusieurs millions de
            # tokens (médiane constatée : 266K, moyenne : 7,9M).
            compaction = {
              auto = true;
              tail_turns = 12;
            };

            # Pas de partage public des sessions.
            share = "disabled";

            agent = {
              # PLAN : même modèle que build, effort "high" par défaut.
              plan = {
                model = "opencode-go/deepseek-v4.1-flash";
                variant = "high";
              };

              # BUILD : écriture du code + boucle de correction clippy/tests.
              build = {
                model = "opencode-go/deepseek-v4.1-flash";
                variant = "high";
              };

              # OPS : maintenance distante de hyper depuis l'app iPhone.
              # Les approbations viennent du bloc `permission` global ; ce
              # prompt ne fait que cadrer le contexte et le workflow de deploy.
              # `default_agent = "ops"` est posé par hosts/hyper/home.nix.
              ops = {
                description = "Maintenance de hyper à distance et pipeline PR/CI.";
                mode = "primary";
                model = "opencode-go/deepseek-v4.1-flash";
                variant = "high";
                prompt = ''
                  Tu opères hyper à distance depuis l'app OpenCode et tu portes
                  tout le flux git/PR du dépôt Nixos.

                  - Le clone principal /home/logikdev/Homelab/Nixos reste sur
                    `main` propre. Pour une feature, crée un worktree dédié :
                    `.worktrees/<slug>` sur la branche `feat/<slug>`
                    (`git worktree add .worktrees/<slug> -b feat/<slug>`), et
                    travaille dedans.
                  - Lis AGENTS.md et respecte ses conventions (git, treefmt,
                    checks de doc, pièges restic/pgBackRest).
                  - Planifie d'abord ; n'édite qu'après avoir compris l'état.
                  - Dans le worktree : `nix fmt`, `git add` des nouveaux fichiers,
                    `nix flake check` vert, un commit au message Conventionnel
                    (le titre de PR portera le message final : le squash crée un
                    commit neuf), `git push -u origin feat/<slug>`, puis
                    `gh pr create` (titre = message final, corps = template de PR).
                  - Ne merge jamais une PR : `gh pr merge` reste une porte
                    humaine sur GitHub. La revue de PR est faite par le job CI
                    `review` (non bloquant) ; le `reviewer` local reste pour les
                    plans.
                  - Le merge squash sur `main` déclenche le job `deploy` de la CI
                    (`homelab-deploy --skip-sync`), seul chemin d'activation
                    normal de hyper. N'appelle pas `nh`/`homelab-deploy` pour
                    activer une feature ; en cas de panne de la CI, signale-le
                    et demande avant tout déploiement manuel.
                  - Après merge : `git fetch`, `git pull --ff-only` sur `main` dans
                    le clone principal, supprime le worktree
                    (`git worktree remove .worktrees/<slug>`) et la branche
                    `feat/<slug>`.
                  - Ne touche pas aux secrets. Pour sudo, restart, rm, reset/clean
                    ou toute commande destructive : explique la commande et
                    attends l'approbation dans l'app.
                '';
              };

              # SEMIS : capture et maturation d'idées dans le hub dédié.
              # Les permissions restent globales (bloc `permission`) ; ce
              # prompt ne cadre que le répertoire et les portes humaines.
              semis = {
                description = "Capture et maturation d'idées dans le hub semis.";
                mode = "primary";
                model = "opencode-go/deepseek-v4.1-flash";
                variant = "high";
                prompt = ''
                  Tu travailles dans /home/logikdev/Homelab/semis, le hub (corpus). Lis son AGENTS.md.
                  Le corpus vit dans ce dépôt ; l'outil `semis` est la CLI du dépôt
                  public semis-cli, installée sur m4 et hyper.

                  - Toutes les commandes : `semis …` depuis le hub.
                  - Capture : `semis new …` (commits locaux autorisés).
                  - Promotion : `semis promote <I-id>` crée le fichier de
                    spec ; écrire la prose dedans, ne jamais créer ce fichier.
                  - Statuts et liens uniquement via la CLI (`status`, `promote`,
                    `ticket`, `link`, `release`) ; ne jamais éditer le frontmatter à la main.
                  - Après exécution : `status <T-id> fait` puis `release <S-id>` quand
                    plus rien n'est ouvert. `en-cours` et `livree` sont déduits, jamais posés.
                  - Bug ou évolution après livraison : ticket `--type` sur la même spec ;
                    besoin changé : `new --suite-de <I-id>`, puis maturation complète.
                  - Portes humaines : `mure`, spec `validee` et découpage ne se
                    font que sur décision explicite.
                  - Bump de l'outil : un ticket unique du hub aligne le pin de sa flake
                    et l'input `semis` de nixos-config ; jamais un `nix flake update` global.
                  - Push seulement sur demande ; signale les commits non poussés.
                  - `semis check` après toute écriture manuelle.
                '';
              };

              # EDITOR : profil lecture seule conservé pour un usage manuel
              # (`opencode --agent editor`). nixvim ne lance plus opencode
              # depuis le lot « app iPhone » (le plugin opencode.nvim est
              # v1-only). Même profil que reviewer/synth (bash compris).
              editor = {
                description = "Profil lecture seule (inspection, plan). Aucune modification.";
                model = "opencode-go/deepseek-v4.1-flash";
                variant = "low";
                tools = {
                  write = false;
                  edit = false;
                  bash = false;
                };
              };

              # REVIEWER : relecture technique du plan, en lecture seule.
              # bash = false : `run_opencode` passe --auto (toute permission est
              # auto-approuvée) ; sans cela un `tee`/`rm` suffirait à écrire
              # pendant une phase d'analyse.
              # Utilisé par le job CI `review` pour le diff d'une PR (et
              # localement pour relire un plan). La revue de PR est non
              # bloquante au démarrage ; le reviewer local ne remplace pas le job.
              reviewer = {
                description = "Relecture technique (plan local ou diff de PR en CI), en lecture seule. Aucune modification.";
                model = "opencode-go/deepseek-v4.1-flash";
                variant = "low";
                tools = {
                  write = false;
                  edit = false;
                  bash = false;
                };
              };

              # SYNTH : fusionne plan et reviews en plan atomique, en lecture seule.
              synth = {
                description = "Fusionne plan et reviews en plan atomique, en lecture seule. Aucune modification.";
                model = "opencode-go/deepseek-v4.1-flash";
                variant = "low";
                tools = {
                  write = false;
                  edit = false;
                  bash = false;
                };
              };

              # EXPLORE (built-in) : lecture/recherche en sous-agent, cheap.
              explore = {
                model = "opencode-go/mimo-v2.6-flash";
                variant = "low";
              };

              # SCOUT : sous-agent de recherche / lecture de code, sans édition.
              # Modèle ultra bon marché pour préserver la marge des limites 5h.
              scout = {
                description = "Recherche et lecture de code, repérage. Aucune édition.";
                mode = "subagent";
                model = "opencode-go/mimo-v2.6-flash";
                variant = "low";
                tools = {
                  write = false;
                  edit = false;
                };
              };
            };

            # Pipeline PR : l'agent committe, pousse sa branche et ouvre la PR
            # (la porte humaine est la PR sur GitHub, mergée par l'humain :
            # `gh pr merge*` reste en ask). OpenCode applique la dernière règle
            # qui matche, donc le catch-all "*" doit précéder les règles
            # spécifiques (DAG).
            #
            # Les règles d'administration (sudo, deploy, restart, purge) sont
            # globales : l'agent `ops` de hyper les hérite, et les sessions m4
            # en profitent aussi. Les commandes disque destructrices sont
            # refusées, pas seulement demandées.
            permission = {
              edit = "allow";
              bash = {
                "*" = lib.hm.dag.entryBefore [
                  "git commit*"
                  "git push*"
                  "gh pr create*"
                  "gh pr merge*"
                  "git reset --hard*"
                  "git clean*"
                  "rm *"
                  "sudo *"
                  "nh *"
                  "nixos-rebuild *"
                  "darwin-rebuild *"
                  "home-manager *"
                  "homelab-deploy *"
                  "systemctl restart *"
                  "systemctl stop *"
                  "systemctl start *"
                  "systemctl enable *"
                  "systemctl disable *"
                  "systemctl reload *"
                  "systemctl daemon-reload"
                  "systemctl mask *"
                  "systemctl unmask *"
                  "podman *"
                  "docker *"
                  "nix-collect-garbage *"
                  "nix-store --delete *"
                  "reboot"
                  "poweroff"
                  "shutdown"
                  "mkfs*"
                  "wipefs*"
                  "parted*"
                  "fdisk*"
                  "sgdisk*"
                  "zpool destroy*"
                  "zfs destroy*"
                  "dd if=*of=/dev/*"
                  "cryptsetup*"
                ] "allow";
                "git commit*" = "allow";
                "git push*" = "allow";
                "gh pr create*" = "allow";
                "gh pr merge*" = "ask";
                "git reset --hard*" = "ask";
                "git clean*" = "ask";
                "rm *" = "ask";
                "sudo *" = "ask";
                "nh *" = "ask";
                "nixos-rebuild *" = "ask";
                "darwin-rebuild *" = "ask";
                "home-manager *" = "ask";
                "homelab-deploy *" = "ask";
                "systemctl restart *" = "ask";
                "systemctl stop *" = "ask";
                "systemctl start *" = "ask";
                "systemctl enable *" = "ask";
                "systemctl disable *" = "ask";
                "systemctl reload *" = "ask";
                "systemctl daemon-reload" = "ask";
                "systemctl mask *" = "ask";
                "systemctl unmask *" = "ask";
                "podman *" = "ask";
                "docker *" = "ask";
                "nix-collect-garbage *" = "ask";
                "nix-store --delete *" = "ask";
                "reboot" = "ask";
                "poweroff" = "ask";
                "shutdown" = "ask";
                "mkfs*" = "deny";
                "wipefs*" = "deny";
                "parted*" = "deny";
                "fdisk*" = "deny";
                "sgdisk*" = "deny";
                "zpool destroy*" = "deny";
                "zfs destroy*" = "deny";
                "dd if=*of=/dev/*" = "deny";
                "cryptsetup*" = "deny";
              };
            };
          };
        };
      };
  };
}
