{ inputs, ... }:
let
  # Les noms d'hôtes viennent du flake, pas d'une liste à maintenir : ajouter
  # une `nixosConfigurations.*` suffit à la rendre déployable. `attrNames` ne
  # force pas les configurations elles-mêmes — pas de récursion, bien que le
  # module home-manager ci-dessous soit lui-même importé par m4.
  darwinHosts = builtins.attrNames inputs.self.darwinConfigurations;
  nixosHosts = builtins.attrNames inputs.self.nixosConfigurations;

  mkDeploy =
    pkgs:
    pkgs.writers.writeNuBin "homelab-deploy" {
      makeWrapperArgs = [
        # `--prefix` et non `--set` : `darwin-rebuild` n'est pas un paquet, il
        # vient du PATH ambiant de m4 et `nh darwin switch` l'appelle.
        #
        # `openssh` est volontairement ABSENT. `nh --target-host` appelle `ssh`,
        # et sur darwin ce doit être celui d'Apple : `~/.ssh/config` porte
        # `UseKeychain yes`, une option propre à macOS que l'OpenSSH de nixpkgs
        # rejette (« Bad configuration option: usekeychain », fatal). Un
        # `--prefix` avec nixpkgs masquerait /usr/bin/ssh et casserait tout
        # déploiement distant. L'ssh ambiant est garanti présent sur les deux
        # plateformes. Le check en contient une garde.
        "--prefix"
        "PATH"
        ":"
        (pkgs.lib.makeBinPath [
          pkgs.nh
          pkgs.nix
          # Synchronisation git du clone avant le check (fetch + avance
          # rapide seulement sur `main` avec un arbre propre).
          pkgs.git
        ])
        "--set"
        "HOMELAB_DARWIN_HOSTS"
        (builtins.concatStringsSep "," darwinHosts)
        "--set"
        "HOMELAB_NIXOS_HOSTS"
        (builtins.concatStringsSep "," nixosHosts)
      ];
    } (builtins.readFile ./homelab-deploy.nu);
in
{
  # Remplace l'ancien `nrt` (`ssh hyper -- 'nh os switch'`) : plus aucun ssh
  # écrit à la main, cf. l'en-tête du script.
  perSystem =
    { pkgs, ... }:
    {
      packages.homelab-deploy = mkDeploy pkgs;

      # Teste le branchement des hôtes sans rien déployer (`--dry` rend la
      # commande `nh` au lieu de l'exécuter). La syntaxe du `.nu` est déjà
      # couverte par `checks.nu-check`, qui ratisse `modules/**/*.nu`.
      # Teste le branchement des hôtes sans rien déployer : `--dry` rend la
      # commande `nh` au lieu de l'exécuter, et `HOMELAB_LOCAL_HOST` fixe la
      # machine courante — les builds darwin ne tournent pas en sandbox, donc
      # sans ce seam le hostname réel fuit et le check dépend de la machine.
      #
      # La syntaxe du `.nu` est déjà couverte par `checks.nu-check`, qui
      # ratisse `modules/**/*.nu`. Ce check-ci couvre ce que le parseur laisse
      # passer : une parenthèse de prose dans une chaîne interpolée est une
      # sous-expression valide qui n'échoue qu'à l'exécution.
      checks.homelab-deploy =
        pkgs.runCommand "homelab-deploy-tests"
          {
            nativeBuildInputs = [ (mkDeploy pkgs) ];
          }
          ''
            export HOME=$TMPDIR

            # `flake-dir` est résolu même sous `--dry` : le bac à sable n'a ni
            # NH_OS_FLAKE ni flake.nix, on lui en fournit un.
            mkdir -p "$TMPDIR/flake"
            touch "$TMPDIR/flake/flake.nix"
            export NH_OS_FLAKE="$TMPDIR/flake"

            # La garde anti-build-concurrent est elle aussi résolue sous `--dry`.
            # Sans fixture elle ferait un vrai ssh : les builds darwin ne
            # tournant pas en sandbox, le check joindrait l'hôte et deviendrait
            # non déterministe. On la force donc partout, au repos par défaut.
            printf '%s\n' '     84715  604800 nix-daemon --daemon' > "$TMPDIR/ps-idle"
            {
              printf '%s\n' "   1825679    3666 fish -c nix build /nix/store/aaa-nixos-system-hyper-26.11.drv^* --verbose"
              printf '%s\n' "   1825693    3666 nix build /nix/store/aaa-nixos-system-hyper-26.11.drv^* --verbose"
              printf '%s\n' '     84715  604800 nix-daemon --daemon'
            } > "$TMPDIR/ps-busy"
            export HOMELAB_PS_FIXTURE="$TMPDIR/ps-idle"

            fail=0

            assert() { # <description> <attendu> <obtenu>
              if [ "$2" != "$3" ]; then
                echo "échec : $1" >&2
                echo "  attendu : $2" >&2
                echo "  obtenu  : $3" >&2
                fail=1
              fi
            }

            refuse() { # <description> <commande...>
              local desc="$1"
              shift
              if "$@" >/dev/null 2>&1; then
                echo "échec : $desc aurait dû sortir en erreur" >&2
                fail=1
              fi
            }

            # Hôte darwin en local : switch darwin, jamais de --target-host.
            assert "m4 depuis m4" \
              "nh darwin switch --no-nom -L" \
              "$(HOMELAB_LOCAL_HOST=m4 homelab-deploy m4 --dry)"

            # Sans argument, la cible est la machine locale.
            assert "sans argument depuis hyper" \
              "nh os switch --no-nom -L" \
              "$(HOMELAB_LOCAL_HOST=hyper homelab-deploy --dry)"

            # Hôte NixOS distant : poussé et construit par la cible, élévation
            # sans mot de passe adossée à l'agent SSH (Secretive/Touch ID) ou
            # au mot de passe interactif.
            assert "hyper depuis m4" \
              "nh os switch --target-host hyper --build-host hyper -e passwordless --show-activation-logs --no-nom -L" \
              "$(HOMELAB_LOCAL_HOST=m4 homelab-deploy hyper --dry)"

            # Deux hôtes NixOS : le distant reste distant.
            assert "sonicmaster depuis hyper" \
              "nh os switch --target-host sonicmaster --build-host sonicmaster -e passwordless --show-activation-logs --no-nom -L" \
              "$(HOMELAB_LOCAL_HOST=hyper homelab-deploy sonicmaster --dry)"

            # --nom rend la TUI et retire les logs linéaires.
            assert "hyper avec --nom" \
              "nh os switch --target-host hyper --build-host hyper -e passwordless --show-activation-logs" \
              "$(HOMELAB_LOCAL_HOST=m4 homelab-deploy hyper --dry --nom)"

            # Un hôte darwin ne se déploie pas à distance : nh n'a pas de
            # --target-host pour nix-darwin.
            refuse "m4 visé depuis hyper" \
              env HOMELAB_LOCAL_HOST=hyper homelab-deploy m4 --dry

            # Un hôte absent du flake échoue sans rien lancer.
            refuse "un hôte inconnu" \
              env HOMELAB_LOCAL_HOST=m4 homelab-deploy bogus --dry

            # Une machine locale hors flake échoue plutôt que de déployer au hasard.
            refuse "une machine locale inconnue" \
              env HOMELAB_LOCAL_HOST=portable homelab-deploy --dry

            # `nix flake check` résout son argument depuis le cwd : le chemin du
            # dépôt doit être explicite, sinon l'outil ne marche que lancé
            # depuis le dépôt. Un NH_OS_FLAKE qui ne contient pas de flake.nix
            # doit donc échouer tout de suite, y compris sous --dry.
            mkdir -p "$TMPDIR/vide"
            refuse "un NH_OS_FLAKE sans flake.nix" \
              env HOMELAB_LOCAL_HOST=m4 NH_OS_FLAKE="$TMPDIR/vide" homelab-deploy hyper --dry

            # Et depuis un cwd quelconque, avec un NH_OS_FLAKE valide, ça passe.
            assert "hyper depuis un cwd hors dépôt" \
              "nh os switch --target-host hyper --build-host hyper -e passwordless --show-activation-logs --no-nom -L" \
              "$(cd / && HOMELAB_LOCAL_HOST=m4 homelab-deploy hyper --dry)"

            # Un build déjà en cours sur la cible doit être refusé en le nommant,
            # pas attendu en silence : un `nh --target-host` interrompu
            # localement laisse le `nix build` vivre sur la cible, et le prochain
            # essai patiente derrière ses verrous sans rien afficher.
            refuse "un build deja en cours sur la cible" \
              env HOMELAB_LOCAL_HOST=m4 HOMELAB_PS_FIXTURE="$TMPDIR/ps-busy" \
              homelab-deploy hyper --dry

            # Le message doit nommer les PID, sinon il n'aide pas à débloquer.
            # NB : surtout pas une variable nommée `out` — elle écraserait le
            # `$out` de la dérivation, et le `touch $out` final recevrait ce
            # message découpé en arguments.
            refus=$(env HOMELAB_LOCAL_HOST=m4 HOMELAB_PS_FIXTURE="$TMPDIR/ps-busy" \
              homelab-deploy hyper --dry 2>&1 || true)
            case "$refus" in
              *1825693*) ;;
              *) echo "échec : le refus ne nomme pas les PID en cause" >&2; fail=1 ;;
            esac

            # `--force` passe outre délibérément.
            assert "--force passe outre un build en cours" \
              "nh os switch --target-host hyper --build-host hyper -e passwordless --show-activation-logs --no-nom -L" \
              "$(env HOMELAB_LOCAL_HOST=m4 HOMELAB_PS_FIXTURE="$TMPDIR/ps-busy" homelab-deploy hyper --dry --force)"

            # La garde ne s'applique pas à un déploiement local : rien à sonder.
            assert "garde inapplicable en local" \
              "nh darwin switch --no-nom -L" \
              "$(env HOMELAB_LOCAL_HOST=m4 HOMELAB_PS_FIXTURE="$TMPDIR/ps-busy" homelab-deploy m4 --dry)"

            # Garde de non-régression : aucun openssh ne doit entrer dans le
            # PATH du wrapper. Celui de nixpkgs ignore `UseKeychain`, propre à
            # macOS, et masquerait /usr/bin/ssh — tout déploiement distant
            # échouerait sur « Bad configuration option: usekeychain ».
            if grep -qa openssh "${mkDeploy pkgs}/bin/homelab-deploy"; then
              echo "échec : un openssh est injecté dans le PATH du wrapper" >&2
              fail=1
            fi

            [ "$fail" = 0 ]
            touch $out
          '';
    };

  flake.modules.homeManager.homelab-deploy =
    { pkgs, ... }:
    {
      home.packages = [
        inputs.self.packages.${pkgs.stdenv.hostPlatform.system}.homelab-deploy
      ];
    };
}
