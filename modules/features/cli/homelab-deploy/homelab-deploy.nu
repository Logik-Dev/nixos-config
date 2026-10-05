# Déploie un hôte du homelab.
#
# Un seul outil pour les trois hôtes, et aucun `ssh` écrit à la main : `nh`
# pousse la configuration par `--target-host` et la fait construire par l'hôte
# cible (`--build-host`) — m4 est aarch64-darwin, elle peut évaluer une config
# NixOS mais pas en bâtir la closure. L'élévation distante passe par
# `passwordless`, adossé au `security.sudo.wheelNeedsPassword = false` du
# module hardening.
#
# `--hostname` est inutile : nh le déduit de `--target-host`.
#
# Les listes d'hôtes sont injectées par le wrapper Nix depuis
# `nixosConfigurations` / `darwinConfigurations` : rien à maintenir ici. Elles
# sont séparées par des virgules — `makeWrapperArgs` est aplati en chaîne puis
# redécoupé par le shell, donc une valeur contenant une espace est scindée.
def main [
  host?: string@hosts # hôte cible ; par défaut la machine locale
  --skip-check        # sauter le `nix flake check` préalable
  --nom               # garder nix-output-monitor (TTY interactif seulement)
  --dry               # afficher la commande `nh` sans rien exécuter
] {
    let local = (local-host)
    let host = $host | default $local
    let known = (hosts)
    if $host not-in $known {
        error make {msg: $"hôte inconnu : ($host) — attendu ($known | str join ', ')"}
    }

    let cmd = (nh-command $host $local $nom)

    # Résolu avant la sortie `--dry` : une mauvaise configuration doit échouer
    # tout de suite, et cela rend le chemin testable — `--dry` l'exerce.
    let flake = (flake-dir)

    if $dry {
        print ($cmd | str join " ")
        return
    }

    if not $skip_check { ^nix flake check $flake }

    try {
        ^$cmd.0 ...($cmd | skip 1)
    } catch {
        # AGENTS.md recommande `^cmd | complete | get exit_code` plutôt que
        # `$env.LAST_EXIT_CODE`. Pas ici : `complete` CAPTURE la sortie, donc un
        # `nh os switch` de plusieurs minutes n'afficherait rien avant la fin.
        # La variable est fiable dans ce cas précis — on la lit après l'échec
        # d'un externe, ce qui la pose (vérifié) ; la réserve d'AGENTS.md porte
        # sur sa lecture AVANT tout externe.
        let code = $env.LAST_EXIT_CODE
        print -e $"nh a échoué, code de sortie ($code)."
        if $host != $local {
            # Piège connu : si l'activation échoue (pilote nvidia), `switch` ne
            # persiste pas la génération. Réessayer `switch` reboucle sur l'échec ;
            # `boot` + redémarrage est la sortie.
            print -e $"La génération n'est PAS persistée. Ne pas réessayer `switch`."
            print -e $"Suite : nixos-rebuild boot --flake ($flake)#($host) --target-host ($host), puis reboot."
        }
        exit 1
    }
}

# Racine du dépôt. `nix flake check` résout son argument depuis le répertoire
# courant : sans ce chemin explicite, lancer l'outil depuis ailleurs que le
# dépôt échoue sur « could not find a flake.nix file ». On réutilise
# `NH_OS_FLAKE`, que `programs.nh.osFlake` déclare déjà et dont `nh` se sert
# lui-même — une seule source de vérité.
def flake-dir [] {
    let dir = $env | get -o NH_OS_FLAKE | default ""
    let dir = if ($dir | is-empty) { $env.PWD } else { $dir }
    if not ($dir | path join "flake.nix" | path exists) {
        error make {msg: $"aucun flake.nix dans ($dir) — NH_OS_FLAKE est-il bien posé ?"}
    }
    $dir
}

# Nom de la machine courante. `HOMELAB_LOCAL_HOST` n'est qu'un seam de test :
# les builds darwin ne tournent pas en sandbox, donc le hostname réel fuit dans
# les checks et les rendrait dépendants de la machine.
def local-host [] {
    let override = $env | get -o HOMELAB_LOCAL_HOST | default ""
    if ($override | is-empty) {
        sys host | get hostname
    } else { $override }
}

# Hôtes connus, injectés par le wrapper Nix.
def hosts [] {
    (env-hosts "HOMELAB_DARWIN_HOSTS") ++ (env-hosts "HOMELAB_NIXOS_HOSTS")
}

def env-hosts [name: string] {
    $env | get -o $name | default "" | split row "," | where ($it | is-not-empty)
}

# Construit l'invocation `nh` : darwin local, NixOS local, ou NixOS distant.
def nh-command [host: string, local: string, nom: bool] {
    # nix-output-monitor est une TUI : elle n'écrit rien dans un pipe. Sans TTY
    # (agent, overseer, CI) le déploiement paraît figé — d'où des logs de build
    # linéaires par défaut.
    let out = (if $nom { [] } else { ["--no-nom" "-L"] })

    if $host in (env-hosts "HOMELAB_DARWIN_HOSTS") {
        if $host != $local {
            error make {msg: $"($host) est un hôte darwin : déploiement local seulement, or la machine courante est ($local)"}
        }
        # `nh darwin switch` élève lui-même : sur m4 c'est Touch ID, donc un TTY
        # est requis — inutilisable depuis un agent.
        ["nh" "darwin" "switch"] ++ $out
    } else if $host == $local {
        ["nh" "os" "switch"] ++ $out
    } else {
        [
            "nh"
            "os"
            "switch"
            "--target-host" $host
            "--build-host" $host
            "-e" "passwordless"
            "--show-activation-logs"
        ] ++ $out
    }
}
