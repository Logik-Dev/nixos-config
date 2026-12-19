# Déploie un hôte du homelab.
#
# Un seul outil pour les trois hôtes, et aucun `ssh` écrit à la main : `nh`
# pousse la configuration par `--target-host` et la fait construire par l'hôte
# cible (`--build-host`) — m4 est aarch64-darwin, elle peut évaluer une config
# NixOS mais pas en bâtir la closure. Pour logikdev, l'élévation passe par
# l'agent SSH forwardé (Secretive/Touch ID, `sudo` PAM sshAgentAuth) ou par le
# mot de passe du compte ; le runner CI dédié `github-deploy` a son propre
# NOPASSWD.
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
  --skip-sync         # ne pas fetch/avancer le clone avant le déploiement
  --nom               # garder nix-output-monitor (TTY interactif seulement)
  --dry               # afficher la commande `nh` sans rien exécuter
  --force             # passer outre un build déjà en cours sur la cible
] {
    let local = (local-host)
    let host = $host | default $local
    let known = (hosts)
    if $host not-in $known {
        error make {msg: $"hôte inconnu : ($host) — attendu ($known | str join ', ')"}
    }

    let cmd = (nh-command $host $local $nom)

    # Résolus avant la sortie `--dry` : une mauvaise configuration doit échouer
    # tout de suite, et cela rend ces chemins testables — `--dry` les exerce.
    let flake = (flake-dir)

    if $host != $local and not $force {
        let busy = (remote-builds $host)
        if $busy != null and ($busy | is-not-empty) {
            print -e $"($host) construit déjà sa configuration :"
            for b in $busy { print -e $"  PID ($b.pid), depuis ($b.age) s" }
            print -e ""
            print -e "Interrompre `nh` localement NE tue pas le build distant : relancer"
            print -e "attendrait en silence les verrous du précédent, sans rien afficher."
            print -e $"Tuer : ssh -t ($host) 'sudo kill <PID>'. Ou --force pour passer outre."
            exit 1
        }
    }

    if $dry {
        print ($cmd | str join " ")
        return
    }

    if not $skip_sync { sync-repo $flake }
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

# Builds de la configuration de `host` déjà en cours SUR la cible. Rend `null`
# quand la sonde est indisponible (pas de réseau, ssh en échec) : la garde est
# une aide, pas un verrou sur la connectivité — `nh` échouera de lui-même avec
# un message plus clair.
#
# Pourquoi une sonde distante et pas un simple verrou local : le cas qui mord
# est l'orphelin. Un `nh --target-host` interrompu localement laisse le
# `nix build` vivre sur la cible, et le prochain essai attend ses verrous sans
# rien afficher. Seule la cible sait.
#
# `HOMELAB_PS_FIXTURE` est un seam de test : il évite tout réseau dans les
# checks, qui seraient sinon non déterministes — les builds darwin ne tournent
# pas en sandbox et joindraient réellement l'hôte.
def remote-builds [host: string] {
    let fixture = $env | get -o HOMELAB_PS_FIXTURE | default ""
    let raw = (if ($fixture | is-not-empty) {
        open --raw $fixture
    } else {
        # `complete` est licite ici : sortie minuscule, rien à streamer.
        let probe = (^ssh -o BatchMode=yes -o ConnectTimeout=5 $host ps -eo "pid=,etimes=,args=" | complete)
        if $probe.exit_code != 0 { return null }
        $probe.stdout
    })

    $raw
    | lines
    | each {|l| $l | str trim }
    | where ($it | str contains $"nixos-system-($host)")
    | where ($it | str contains "build")
    | each { |l|
        let f = $l | split row --regex '\s+'
        { pid: $f.0, age: ($f.1 | into int) }
      }
}

# Met le clone à jour avant de construire. `git fetch` est en lecture ;
# l'avance rapide n'a lieu que sur `main` avec un arbre propre, pour ne jamais
# déplacer du travail en cours.
def sync-repo [flake: string] {
    # Chaque hôte a son clone : un fetch avant de construire évite de déployer
    # un état en retard sur origin. L'avance rapide est conditionnelle — un
    # arbre sale ou une autre branche signifie qu'une session travaille, on ne
    # la déplace pas.
    if not ($flake | path join ".git" | path exists) { return }

    let fetch = (^git -C $flake fetch --quiet | complete)
    if $fetch.exit_code != 0 {
        print -e "git fetch a échoué : clone non synchronisé (réseau ou deploy key ?)."
        print -e ($fetch.stderr | str trim)
        return
    }

    let count = (^git -C $flake rev-list --count main..origin/main | complete)
    if $count.exit_code != 0 { return }
    let behind = $count.stdout | str trim | into int
    if $behind == 0 { return }

    let branch = (^git -C $flake symbolic-ref --quiet --short HEAD | complete)
    let branch_name = $branch.stdout | str trim
    let status = (^git -C $flake status --porcelain | complete)
    if $branch.exit_code != 0 or $branch_name != "main" or ($status.stdout | is-not-empty) {
        print -e $"clone en retard de ($behind) commit(s) : pas de synchronisation automatique (hors main ou arbre non propre)."
        return
    }

    let merge = (^git -C $flake merge --ff-only --quiet origin/main | complete)
    if $merge.exit_code != 0 {
        print -e "git merge --ff-only a échoué : le clone reste en retard (divergence ?)."
        print -e ($merge.stderr | str trim)
        return
    }
    print $"clone mis à jour : ($behind) commit(s) intégré(s) depuis origin."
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
        error make {
            msg: $"aucun flake.nix dans ($dir) — NH_OS_FLAKE est-il bien posé ?"
        }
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
            error make {
                msg: $"($host) est un hôte darwin : déploiement local seulement, or la machine courante est ($local)"
            }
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
            "--target-host", $host
            "--build-host", $host
            # `auto` utilise sudo avec PAM (agent SSH/Touch ID) et demande le
            # mot de passe si nécessaire. Pour une cible distante, nh lit ce
            # mot de passe localement puis le transmet sur stdin avec `ssh -T` :
            # il ne faut donc pas allouer de TTY distant.
            "-e", "auto"
            "--show-activation-logs"
        ] ++ $out
    }
}
