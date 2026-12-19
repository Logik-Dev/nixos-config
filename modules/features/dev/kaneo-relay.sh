# shellcheck shell=bash
# Relaie un événement GitHub vers le webhook Kaneo.
#
# Les ports du routeur étant fermés, GitHub ne peut pas joindre Kaneo :
# une GitHub App « Active » désactivée + ce relais exécuté sur le runner
# self-hosted hyper-relay reconstituent le webhook (signature HMAC-SHA256 avec le
# même secret). Le payload ne porte pas `installation.id`, on l'injecte avant
# de signer.
#
# Deux modes :
# - `direct` (défaut) : relaie le payload authentique fourni par GitHub dans
#   GITHUB_EVENT_PATH (événements issues/issue_comment, workflow de main).
# - `poll` : rattrape périodiquement les événements PR/push via l'API GitHub
#   (GET /repos/{repo}/events) et reconstruit les payloads depuis l'API
#   (PR/commit relus, forks écartés) — aucun workflow déclenché par une
#   branche n'exécute de code sur le runner hyper-relay.
secret_file="${KANEO_GITHUB_WEBHOOK_SECRET_FILE:-/run/agenix/kaneo-github-webhook-secret}"
endpoint="${KANEO_WEBHOOK_URL:-http://127.0.0.1:5173/api/github-integration/webhook}"
api_url="${KANEO_GITHUB_API_URL:-https://api.github.com}"
umask 077
lock_file="${KANEO_RELAY_LOCK:-/var/lib/kaneo-relay/kaneo-relay.lock}"
poll_lock="${KANEO_RELAY_POLL_LOCK:-/var/lib/kaneo-relay/poll.lock}"
state_file="${KANEO_RELAY_STATE:-/var/lib/kaneo-relay/state.json}"
failure_file="${KANEO_RELAY_FAILURES:-${state_file}.failures.json}"
max_attempts="${KANEO_RELAY_MAX_ATTEMPTS:-3}"

if [[ ! -r "$secret_file" ]]; then
  echo "kaneo-relay: secret illisible : $secret_file" >&2
  exit 1
fi

installation_id="${KANEO_GITHUB_INSTALLATION_ID:-}"
if [[ ! "$installation_id" =~ ^[0-9]+$ ]]; then
  echo "kaneo-relay: KANEO_GITHUB_INSTALLATION_ID invalide" >&2
  exit 1
fi

if [[ ! "$max_attempts" =~ ^[1-9][0-9]*$ ]]; then
  echo "kaneo-relay: KANEO_RELAY_MAX_ATTEMPTS invalide" >&2
  exit 1
fi

mode="${1:-direct}"
tmpdir="$(mktemp -d)"
trap 'rm -rf "$tmpdir"' EXIT
mkdir -p "$(dirname "$lock_file")"
exec 9>>"$lock_file"

# Le secret n'est jamais passé en argument (visible dans /proc/<pid>/cmdline) :
# Python lit le fichier et le payload directement.
sign_payload() {
  python3 - "$secret_file" "$1" <<'PY'
import hashlib, hmac, sys

secret_path, payload_path = sys.argv[1], sys.argv[2]
with open(secret_path, "rb") as f:
    key = b"".join(f.read().splitlines())
if not key:
    print("kaneo-relay: secret vide", file=sys.stderr)
    sys.exit(1)
with open(payload_path, "rb") as f:
    data = f.read()
print(hmac.new(key, data, hashlib.sha256).hexdigest())
PY
}

post_event() {
  local event_name="$1" payload_file="$2" delivery_id="$3" signature rc=0
  signature="$(sign_payload "$payload_file")" || return 1
  # Sérialise les POST locaux (plusieurs runs peuvent finir en parallèle),
  # puis relâche immédiatement le verrou (y compris en cas d'échec).
  flock 9 || return 1
  curl -fsS --max-time 15 -X POST "$endpoint" \
    -H "Content-Type: application/json" \
    -H "X-GitHub-Event: $event_name" \
    -H "X-GitHub-Delivery: $delivery_id" \
    -H "X-Hub-Signature-256: sha256=$signature" \
    --data-binary @"$payload_file" || rc=$?
  flock -u 9 || true
  if ((rc != 0)); then
    return "$rc"
  fi
  echo
}

# Le jeton passe par la config lue sur stdin (jamais en argument de curl).
api_get() {
  curl -fsS --max-time 30 --config - \
    "${api_url}/repos/${GITHUB_REPOSITORY:?GITHUB_REPOSITORY manquant}$1" <<EOF
header = "Authorization: Bearer ${GITHUB_TOKEN}"
header = "Accept: application/vnd.github+json"
header = "X-GitHub-Api-Version: 2022-11-28"
EOF
}

inject_installation() {
  jq -c --argjson id "$installation_id" '
    if (.installation.id? // null) == null then . + {installation: {id: $id}} else . end
  ' "$1" > "$2"
}

# Conserve les identifiants les plus récents (tri numérique croissant, on
# garde la fin), pas les plus anciens.
mark_seen() {
  local id="$1" tmp_state
  tmp_state="$(mktemp "${state_file}.XXXXXX")"
  jq --arg id "$id" '([$id] + .) | unique | sort_by(tonumber) | .[-500:]' \
    "$state_file" > "$tmp_state"
  mv "$tmp_state" "$state_file"
}

record_failure() {
  local id="$1" tmp_fail attempts
  if [[ -f "$failure_file" ]]; then
    attempts="$(jq -r --arg id "$id" '.[$id] // 0' "$failure_file")" || return 1
  else
    printf '{}\n' > "$failure_file"
    attempts=0
  fi
  tmp_fail="$(mktemp "${failure_file}.XXXXXX")"
  jq --arg id "$id" --argjson n "$((attempts + 1))" '.[$id] = $n' \
    "$failure_file" > "$tmp_fail"
  mv "$tmp_fail" "$failure_file"
  echo "$((attempts + 1))"
}

clear_failure() {
  local id="$1" tmp_fail
  [[ -f "$failure_file" ]] || return 0
  tmp_fail="$(mktemp "${failure_file}.XXXXXX")"
  jq --arg id "$id" 'del(.[$id])' "$failure_file" > "$tmp_fail"
  mv "$tmp_fail" "$failure_file"
}

# Traite un événement du flux /events. Retourne 0 aussi pour les événements
# ignorés (fork, branche protégée, action non relayée) ; un code non nul
# signale un échec à réessayer au prochain poll.
process_event() {
  local event="$1" id type event_repo action pr_number pr_repo ref head branch
  id="$(jq -r '.id' <<<"$event")" || return 1
  type="$(jq -r '.type // ""' <<<"$event")" || return 1
  event_repo="$(jq -r '.repo.name // ""' <<<"$event")" || return 1
  if [[ "$event_repo" != "$GITHUB_REPOSITORY" ]]; then
    return 0
  fi
  # Jamais le payload d'événement en argument de jq (argv visible) : fichier.
  printf '%s\n' "$event" > "$tmpdir/event.json" || return 1

  case "$type" in
    PullRequestEvent)
      action="$(jq -r '.payload.action // ""' <<<"$event")" || return 1
      if [[ "$action" == "merged" ]]; then
        action="closed"
      fi
      if [[ "$action" != "opened" && "$action" != "closed" ]]; then
        return 0
      fi
      pr_number="$(jq -r '.payload.number // .payload.pull_request.number // empty' <<<"$event")" || return 1
      if [[ ! "$pr_number" =~ ^[0-9]+$ ]]; then
        return 0
      fi
      api_get "/pulls/${pr_number}" > "$tmpdir/pr.json" || return 1
      pr_repo="$(jq -r '.head.repo.full_name // ""' "$tmpdir/pr.json")" || return 1
      if [[ "$pr_repo" != "$GITHUB_REPOSITORY" ]]; then
        echo "kaneo-relay: PR #${pr_number} d'un fork (${pr_repo}) — ignorée" >&2
        return 0
      fi
      jq -n \
        --argjson inst "$installation_id" \
        --arg action "$action" \
        --slurpfile ev "$tmpdir/event.json" \
        --slurpfile repo "$tmpdir/repo.json" \
        --slurpfile pr "$tmpdir/pr.json" '
        {
          action: $action,
          number: $pr[0].number,
          pull_request: {
            number: $pr[0].number,
            title: $pr[0].title,
            body: $pr[0].body,
            html_url: $pr[0].html_url,
            state: $pr[0].state,
            draft: $pr[0].draft,
            merged: $pr[0].merged,
            merged_at: $pr[0].merged_at,
            created_at: $pr[0].created_at,
            updated_at: $pr[0].updated_at,
            closed_at: $pr[0].closed_at,
            head: {
              ref: $pr[0].head.ref,
              sha: $pr[0].head.sha,
              repo: { full_name: $pr[0].head.repo.full_name }
            },
            base: { ref: $pr[0].base.ref, sha: $pr[0].base.sha },
            user: (
              if $pr[0].user != null
              then { login: $pr[0].user.login, avatar_url: $pr[0].user.avatar_url }
              else null
              end
            )
          },
          repository: ($repo[0] | {
            id,
            name,
            full_name,
            html_url,
            owner: { login: .owner.login }
          }),
          sender: (
            if $ev[0].actor != null
            then { login: $ev[0].actor.login, avatar_url: $ev[0].actor.avatar_url }
            else null
            end
          ),
          installation: { id: $inst }
        }' > "$tmpdir/payload.json" || return 1
      post_event "pull_request" "$tmpdir/payload.json" "event-${id}" || return 1
      ;;

    PushEvent)
      ref="$(jq -r '.payload.ref // ""' <<<"$event")" || return 1
      head="$(jq -r '.payload.head // ""' <<<"$event")" || return 1
      case "$ref" in
        refs/heads/*) ;;
        *)
          return 0
          ;;
      esac
      branch="${ref#refs/heads/}"
      case "$branch" in
        main | master | develop | staging | production)
          return 0
          ;;
      esac
      if [[ ! "$head" =~ ^[0-9a-f]{40}$ || "$head" =~ ^0+$ ]]; then
        return 0
      fi
      api_get "/commits/${head}" > "$tmpdir/commit.json" || return 1
      jq -n \
        --argjson inst "$installation_id" \
        --slurpfile ev "$tmpdir/event.json" \
        --arg ref "$ref" \
        --arg head "$head" \
        --slurpfile repo "$tmpdir/repo.json" \
        --slurpfile commit "$tmpdir/commit.json" '
        {
          ref: $ref,
          after: $head,
          head_commit: {
            id: $head,
            message: $commit[0].commit.message,
            author: { name: $commit[0].commit.author.name },
            timestamp: $commit[0].commit.author.date
          },
          repository: ($repo[0] | {
            id,
            name,
            full_name,
            html_url,
            owner: { login: .owner.login }
          }),
          sender: (
            if $ev[0].actor != null
            then { login: $ev[0].actor.login, avatar_url: $ev[0].actor.avatar_url }
            else null
            end
          ),
          installation: { id: $inst }
        }' > "$tmpdir/payload.json" || return 1
      post_event "push" "$tmpdir/payload.json" "event-${id}" || return 1
      ;;

    *)
      return 0
      ;;
  esac
}

case "$mode" in
  direct)
    event_name="${GITHUB_EVENT_NAME:-}"
    event_path="${GITHUB_EVENT_PATH:-}"
    if [[ -z "$event_name" || ! -r "$event_path" ]]; then
      echo "kaneo-relay: GITHUB_EVENT_NAME/GITHUB_EVENT_PATH manquant" >&2
      exit 1
    fi
    delivery_id="${GITHUB_RUN_ID:-manual}-${GITHUB_RUN_ATTEMPT:-1}"
    inject_installation "$event_path" "$tmpdir/payload.json"
    post_event "$event_name" "$tmpdir/payload.json" "$delivery_id"
    ;;

  poll)
    if [[ ! "${GITHUB_TOKEN:-}" =~ ^[A-Za-z0-9_.-]+$ ]]; then
      echo "kaneo-relay: GITHUB_TOKEN manquant ou invalide" >&2
      exit 1
    fi
    state_dir="$(dirname "$state_file")"
    mkdir -p "$state_dir"
    mkdir -p "$(dirname "$poll_lock")"
    exec 8>>"$poll_lock"
    flock 8

    api_get "" > "$tmpdir/repo.json"
    : > "$tmpdir/events.jsonl"
    page=1
    while ((page <= 3)); do
      api_get "/events?per_page=100&page=${page}" > "$tmpdir/page.json"
      jq -c '.[]' "$tmpdir/page.json" >> "$tmpdir/events.jsonl"
      count="$(jq 'length' "$tmpdir/page.json")"
      if ((count < 100)); then
        break
      fi
      page=$((page + 1))
    done
    jq -s '.' "$tmpdir/events.jsonl" > "$tmpdir/events.json"

    if [[ ! -f "$state_file" ]]; then
      # Premier passage : mémorise le curseur sans rejouer l'historique.
      jq '[.[].id] | unique | sort_by(tonumber) | .[-500:]' \
        "$tmpdir/events.json" > "$tmpdir/state.init"
      mv "$tmpdir/state.init" "$state_file"
      echo "kaneo-relay: état initialisé ($(jq 'length' "$state_file") événements)"
      exit 0
    fi
    if ! jq -e 'type == "array"' "$state_file" >/dev/null; then
      echo "kaneo-relay: état corrompu : $state_file" >&2
      exit 1
    fi

    jq --slurpfile state "$state_file" '
      [.[] | . as $e | select(($state[0] | index($e.id)) == null)] | reverse
    ' "$tmpdir/events.json" > "$tmpdir/new.json"

    while IFS= read -r event; do
      id="$(jq -r '.id' <<<"$event")"
      if process_event "$event"; then
        mark_seen "$id"
        clear_failure "$id"
      else
        attempts="$(record_failure "$id")"
        if ((attempts >= max_attempts)); then
          echo "kaneo-relay: événement ${id} abandonné après ${attempts} échecs" >&2
          mark_seen "$id"
          clear_failure "$id"
        else
          echo "kaneo-relay: échec événement ${id} (tentative ${attempts}/${max_attempts}), réessai au prochain poll" >&2
        fi
      fi
    done < <(jq -c '.[]' "$tmpdir/new.json")
    ;;

  *)
    echo "usage: kaneo-relay [direct | poll]" >&2
    exit 2
    ;;
esac
