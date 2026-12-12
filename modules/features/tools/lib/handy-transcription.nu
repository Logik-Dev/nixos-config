# Hook de transcription Handy (macOS).
#
# Handy écrit le texte transcrit sur stdin et colle stdout dans l'app active,
# après le post-traitement LLM éventuel. Une newline finale est retirée.
# Chemin attendu : ~/Library/Application Support/com.pais.handy/hooks/transcription
#
# Le hook est lancé par une app GUI : son PATH se limite à
# /usr/bin:/bin:/usr/sbin:/sbin. Ce script ne dépend donc que des builtins
# Nushell (writeNuBin pose un shebang absolu).
#
# Test manuel :
#   printf 'open code corrige claude code' | nu modules/features/tools/lib/handy-transcription.nu
#
# La liste est volontairement courte : le matching est littéral (regex), pas
# flou, et chaque entrée doit rester sans ambiguïté en prose française. Ajouter
# les termes au fur et à mesure des erreurs observées.

def main [] {
    let input = (open --raw /dev/stdin)

    # Rien à corriger : Handy ne colle rien.
    if ($input | str trim) == "" {
        print -n ""
        return
    }

    let rules = [
        # Agents et outils de dev
        {pattern: '(?i)\bclaude\s+code\b', replacement: 'Claude Code'}
        {pattern: '(?i)\bcloud\s+code\b', replacement: 'Claude Code'}
        {pattern: '(?i)\bopen[\s-]?code\b', replacement: 'opencode'}

        # Nix / homelab
        {pattern: '(?i)\bnix\s*os\b', replacement: 'NixOS'}
        {pattern: '(?i)\bnixos\b', replacement: 'NixOS'}
        {pattern: '(?i)\bnix[\s-]?darwin\b', replacement: 'nix-darwin'}
        {pattern: '(?i)\bhome[\s-]?manager\b', replacement: 'home-manager'}
        {pattern: '(?i)\bflake[\s-]?parts\b', replacement: 'flake-parts'}
        {pattern: '(?i)\blab[\s-]?doc\b', replacement: 'lab-doc'}
        {pattern: '(?i)\blab[\s-]?facts\b', replacement: 'lab-facts'}
        {pattern: '(?i)\bhomelab[\s-]?tools\b', replacement: 'homelab-tools'}
        {pattern: '(?i)\bsonic[\s-]?master\b', replacement: 'sonicmaster'}

        # Services
        {pattern: '(?i)\bq\s+bit\s+torrent\b', replacement: 'qBittorrent'}
        {pattern: '(?i)\bq[\s-]?bittorrent\b', replacement: 'qBittorrent'}
        {pattern: '(?i)\bqbit[\s-]?torrent\b', replacement: 'qBittorrent'}
        {pattern: '(?i)\bpg[\s-]?back[\s-]?rest\b', replacement: 'pgBackRest'}
        {pattern: '(?i)\blidar\b', replacement: 'Lidarr'}
        {pattern: '(?i)\blidarr\b', replacement: 'Lidarr'}
        {pattern: '(?i)\bnavidrome\b', replacement: 'Navidrome'}
        {pattern: '(?i)\btraefik\b', replacement: 'Traefik'}
        {pattern: '(?i)\bauthelia\b', replacement: 'Authelia'}
        {pattern: '(?i)\btail[\s-]?scale\b', replacement: 'Tailscale'}
        {pattern: '(?i)\bsync[\s-]?thing\b', replacement: 'Syncthing'}
        {pattern: '(?i)\bair[\s-]?vpn\b', replacement: 'AirVPN'}
        {pattern: '(?i)\bwire[\s-]?guard\b', replacement: 'WireGuard'}
        {pattern: '(?i)\bmagic[\s-]?dns\b', replacement: 'MagicDNS'}
        {pattern: '(?i)\bpostgres\s*ql\b', replacement: 'PostgreSQL'}
        {pattern: '(?i)\bhome[\s-]?assistant\b', replacement: 'Home Assistant'}
        {
            pattern: '(?i)\bmusic[\s-]?assistant\b'
            replacement: 'Music Assistant'
        }
    ]

    $rules
    | reduce -f $input {|rule, text| $text | str replace -a -r $rule.pattern $rule.replacement }
    | str trim
    | print -n $in
}
