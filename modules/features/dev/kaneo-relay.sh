# shellcheck shell=bash
# Relaie un événement GitHub Actions vers le webhook Kaneo.
#
# Les ports du routeur étant fermés, GitHub ne peut pas joindre Kaneo :
# une GitHub App « Active » désactivée + ce relais exécuté sur le runner
# self-hosted hyper reconstituent le webhook (signature HMAC-SHA256 avec le
# même secret). Le payload Actions ne porte pas `installation.id`, on
# l'injecte avant de signer.
secret_file="${KANEO_GITHUB_WEBHOOK_SECRET_FILE:-/run/agenix/kaneo-github-webhook-secret}"
endpoint="${KANEO_WEBHOOK_URL:-http://127.0.0.1:5173/api/github-integration/webhook}"

if [[ ! -r "$secret_file" ]]; then
  echo "kaneo-relay: secret illisible : $secret_file" >&2
  exit 1
fi
secret="$(tr -d '\r\n' < "$secret_file")"
if [[ -z "$secret" ]]; then
  echo "kaneo-relay: secret vide : $secret_file" >&2
  exit 1
fi

installation_id="${KANEO_GITHUB_INSTALLATION_ID:-}"
if [[ ! "$installation_id" =~ ^[0-9]+$ ]]; then
  echo "kaneo-relay: KANEO_GITHUB_INSTALLATION_ID invalide" >&2
  exit 1
fi

event_name="${GITHUB_EVENT_NAME:-}"
event_path="${GITHUB_EVENT_PATH:-}"
if [[ -z "$event_name" || ! -r "$event_path" ]]; then
  echo "kaneo-relay: GITHUB_EVENT_NAME/GITHUB_EVENT_PATH manquant" >&2
  exit 1
fi

delivery_id="${GITHUB_RUN_ID:-manual}-${GITHUB_RUN_ATTEMPT:-1}"
tmp="$(mktemp)"
trap 'rm -f "$tmp"' EXIT

jq -c --argjson id "$installation_id" '
  if (.installation.id? // null) == null then . + {installation: {id: $id}} else . end
' "$event_path" > "$tmp"

signature="$(openssl dgst -sha256 -hmac "$secret" -r < "$tmp" | cut -d' ' -f1)"

curl -fsS --max-time 15 -X POST "$endpoint" \
  -H "Content-Type: application/json" \
  -H "X-GitHub-Event: $event_name" \
  -H "X-GitHub-Delivery: $delivery_id" \
  -H "X-Hub-Signature-256: sha256=$signature" \
  --data-binary @"$tmp"
echo
