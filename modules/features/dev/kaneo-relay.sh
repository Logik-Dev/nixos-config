# shellcheck shell=bash
# Relaie un événement GitHub vers le webhook Kaneo.
#
# Les ports du routeur étant fermés, GitHub ne peut pas joindre Kaneo :
# une GitHub App « Active » désactivée + ce relais exécuté sur le runner
# self-hosted hyper reconstituent le webhook (signature HMAC-SHA256 avec le
# même secret). Le payload ne porte pas `installation.id`, on l'injecte avant
# de signer.
#
# Deux modes :
# - `direct` (défaut) : relaie le payload authentique fourni par GitHub dans
#   GITHUB_EVENT_PATH (événements issues/issue_comment, workflow de main).
# - `workflow-run <run-id>` : reconstruit l'événement pull_request/push depuis
#   l'API GitHub à partir du run de l'émetteur (workflow sandboxé hyper-pr),
#   sans jamais faire confiance au contenu produit par la branche de la PR.
secret_file="${KANEO_GITHUB_WEBHOOK_SECRET_FILE:-/run/agenix/kaneo-github-webhook-secret}"
endpoint="${KANEO_WEBHOOK_URL:-http://127.0.0.1:5173/api/github-integration/webhook}"
api_url="${KANEO_GITHUB_API_URL:-https://api.github.com}"
lock_file="${KANEO_RELAY_LOCK:-/tmp/kaneo-relay.lock}"

if [[ ! -r "$secret_file" ]]; then
  echo "kaneo-relay: secret illisible : $secret_file" >&2
  exit 1
fi

installation_id="${KANEO_GITHUB_INSTALLATION_ID:-}"
if [[ ! "$installation_id" =~ ^[0-9]+$ ]]; then
  echo "kaneo-relay: KANEO_GITHUB_INSTALLATION_ID invalide" >&2
  exit 1
fi

mode="${1:-direct}"
tmpdir="$(mktemp -d)"
trap 'rm -rf "$tmpdir"' EXIT
mkdir -p "$(dirname "$lock_file")"
exec 9>"$lock_file"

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
  local event_name="$1" payload_file="$2" delivery_id="$3" signature
  signature="$(sign_payload "$payload_file")"
  # Sérialise les POST locaux (plusieurs runs peuvent finir en parallèle).
  flock 9
  curl -fsS --max-time 15 -X POST "$endpoint" \
    -H "Content-Type: application/json" \
    -H "X-GitHub-Event: $event_name" \
    -H "X-GitHub-Delivery: $delivery_id" \
    -H "X-Hub-Signature-256: sha256=$signature" \
    --data-binary @"$payload_file"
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

  workflow-run)
    run_id="${2:-${RELAY_RUN_ID:-}}"
    if [[ ! "$run_id" =~ ^[0-9]+$ ]]; then
      echo "kaneo-relay: identifiant de run invalide" >&2
      exit 1
    fi
    if [[ ! "${GITHUB_TOKEN:-}" =~ ^[A-Za-z0-9_.-]+$ ]]; then
      echo "kaneo-relay: GITHUB_TOKEN manquant ou invalide" >&2
      exit 1
    fi
    api_get "/actions/runs/${run_id}" > "$tmpdir/run.json"
    api_get "" > "$tmpdir/repo.json"

    run_path="$(jq -r '.path // ""' "$tmpdir/run.json")"
    run_event="$(jq -r '.event // ""' "$tmpdir/run.json")"
    run_repo="$(jq -r '.head_repository.full_name // ""' "$tmpdir/run.json")"
    run_sha="$(jq -r '.head_sha // ""' "$tmpdir/run.json")"
    run_branch="$(jq -r '.head_branch // ""' "$tmpdir/run.json")"

    if [[ "$run_path" != ".github/workflows/kaneo-relay-emit.yml" ]]; then
      echo "kaneo-relay: run ${run_id} hors émetteur attendu (${run_path}) — ignoré" >&2
      exit 0
    fi
    if [[ "$run_repo" != "$GITHUB_REPOSITORY" ]]; then
      echo "kaneo-relay: run ${run_id} d'un autre dépôt (${run_repo}) — ignoré" >&2
      exit 0
    fi
    if [[ ! "$run_sha" =~ ^[0-9a-f]{40}$ ]]; then
      echo "kaneo-relay: SHA du run ${run_id} invalide — ignoré" >&2
      exit 0
    fi

    case "$run_event" in
      push)
        if [[ "$run_branch" == "main" || "$run_branch" == "master" || -z "$run_branch" ]]; then
          echo "kaneo-relay: push sur branche protégée (${run_branch}) — ignoré" >&2
          exit 0
        fi
        api_get "/commits/${run_sha}" > "$tmpdir/commit.json"
        jq -n \
          --argjson inst "$installation_id" \
          --arg branch "$run_branch" \
          --arg sha "$run_sha" \
          --slurpfile run "$tmpdir/run.json" \
          --slurpfile repo "$tmpdir/repo.json" \
          --slurpfile commit "$tmpdir/commit.json" '
          {
            ref: ("refs/heads/" + $branch),
            after: $sha,
            head_commit: {
              id: $sha,
              message: $commit[0].commit.message,
              author: { name: $commit[0].commit.author.name },
              timestamp: $commit[0].commit.author.date
            },
            repository: {
              id: $repo[0].id,
              name: $repo[0].name,
              full_name: $repo[0].full_name,
              html_url: $repo[0].html_url,
              owner: { login: $repo[0].owner.login }
            },
            sender: (
              if $run[0].actor != null
              then { login: $run[0].actor.login, avatar_url: $run[0].actor.avatar_url }
              else null
              end
            ),
            installation: { id: $inst }
          }' > "$tmpdir/payload.json"
        post_event "push" "$tmpdir/payload.json" "relay-${run_id}"
        ;;

      pull_request)
        pr_number="$(jq -r '.pull_requests[0].number // empty' "$tmpdir/run.json")"
        if [[ -z "$pr_number" ]]; then
          api_get "/commits/${run_sha}/pulls" > "$tmpdir/pulls.json"
          pr_number="$(jq -r --arg repo "$GITHUB_REPOSITORY" '
            [.[] | select(.head.repo.full_name == $repo)][0].number // empty
          ' "$tmpdir/pulls.json")"
        fi
        if [[ ! "$pr_number" =~ ^[0-9]+$ ]]; then
          echo "kaneo-relay: PR introuvable pour le run ${run_id} — ignoré" >&2
          exit 0
        fi
        api_get "/pulls/${pr_number}" > "$tmpdir/pr.json"
        pr_repo="$(jq -r '.head.repo.full_name // ""' "$tmpdir/pr.json")"
        if [[ "$pr_repo" != "$GITHUB_REPOSITORY" ]]; then
          echo "kaneo-relay: PR #${pr_number} d'un fork (${pr_repo}) — ignorée" >&2
          exit 0
        fi
        jq -n \
          --argjson inst "$installation_id" \
          --slurpfile run "$tmpdir/run.json" \
          --slurpfile repo "$tmpdir/repo.json" \
          --slurpfile pr "$tmpdir/pr.json" '
          def dist($a; $b): if $a >= $b then $a - $b else $b - $a end;
          ($run[0].created_at | fromdateiso8601) as $run_ts
          | ($pr[0].created_at | fromdateiso8601) as $opened_ts
          | (if $pr[0].closed_at != null then ($pr[0].closed_at | fromdateiso8601) else null end) as $closed_ts
          | (if $closed_ts == null or
                dist($run_ts; $opened_ts) <= dist($run_ts; $closed_ts)
             then "opened" else "closed" end) as $action
          | {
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
              repository: {
                id: $repo[0].id,
                name: $repo[0].name,
                full_name: $repo[0].full_name,
                html_url: $repo[0].html_url,
                owner: { login: $repo[0].owner.login }
              },
              sender: (
                if $run[0].actor != null
                then { login: $run[0].actor.login, avatar_url: $run[0].actor.avatar_url }
                else null
                end
              ),
              installation: { id: $inst }
            }' > "$tmpdir/payload.json"
        post_event "pull_request" "$tmpdir/payload.json" "relay-${run_id}"
        ;;

      *)
        echo "kaneo-relay: événement ${run_event} non relayé — ignoré" >&2
        exit 0
        ;;
    esac
    ;;

  *)
    echo "usage: kaneo-relay [direct | workflow-run <run-id>]" >&2
    exit 2
    ;;
esac
