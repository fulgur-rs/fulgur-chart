#!/usr/bin/env bash
# レビュー可能になった PR を GitHub App (fulgur-approver) として approve する。
# クラウド routine から呼ばれる想定。PR のコードは取得・実行せず API 参照のみ。
#
# 必要: bash, curl, jq, openssl
# 環境変数:
#   APPROVER_APP_ID, APPROVER_APP_PRIVATE_KEY   App 認証 (DRY_RUN=1 かつ GH_TOKEN 指定時は不要)
#   PR_NUMBER   指定すればその PR のみ評価 (省略時は対象のオープン PR 全件)
#   DRY_RUN=1   approve を送らず判定結果だけ表示 (GH_TOKEN を読み取りに使う)
#   REPO / AUTHOR / BRANCH_PREFIX で対象を上書き可能
set -euo pipefail

REPO="${REPO:-fulgur-rs/fulgur-chart}"
AUTHOR="${AUTHOR:-mitsuru}"
BRANCH_PREFIX="${BRANCH_PREFIX:-claude/}"
DRY_RUN="${DRY_RUN:-0}"
API="https://api.github.com"
OWNER="${REPO%/*}"
NAME="${REPO#*/}"
SLUG="fulgur-approver"

umask 077
WORK="$(mktemp -d)"
trap 'rm -rf "$WORK"' EXIT

b64url() { openssl base64 -A | tr '+/' '-_' | tr -d '='; }

call() { # call <token> <curl args...>
  local tok="$1"; shift
  curl -fsS -H "Authorization: Bearer $tok" -H "Accept: application/vnd.github+json" \
    -H "X-GitHub-Api-Version: 2022-11-28" "$@"
}

make_jwt() {
  local now header payload sig
  now="$(date +%s)"
  header="$(printf '{"alg":"RS256","typ":"JWT"}' | b64url)"
  payload="$(printf '{"iat":%d,"exp":%d,"iss":"%s"}' "$((now - 60))" "$((now + 540))" "$APPROVER_APP_ID" | b64url)"
  sig="$(printf '%s.%s' "$header" "$payload" | openssl dgst -sha256 -sign "$WORK/app.pem" | b64url)"
  printf '%s.%s.%s' "$header" "$payload" "$sig"
}

# --- 認証 -------------------------------------------------------------
if [ "$DRY_RUN" = "1" ] && [ -n "${GH_TOKEN:-}" ]; then
  TOKEN="$GH_TOKEN"
else
  : "${APPROVER_APP_ID:?APPROVER_APP_ID is required}"
  : "${APPROVER_APP_PRIVATE_KEY:?APPROVER_APP_PRIVATE_KEY is required}"
  key="$APPROVER_APP_PRIVATE_KEY"
  key="${key#\"}"; key="${key%\"}"            # 前後の " を除去
  case "$key" in *$'\n'*) ;; *) key="$(printf '%b' "$key")" ;; esac  # 文字列の \n を実改行へ
  printf '%s\n' "$key" > "$WORK/app.pem"
  openssl rsa -in "$WORK/app.pem" -check -noout >/dev/null 2>&1 \
    || { echo "error: APPROVER_APP_PRIVATE_KEY is not a valid RSA PEM" >&2; exit 1; }
  jwt="$(make_jwt)"
  SLUG="$(call "$jwt" "$API/app" | jq -r .slug)"
  inst="$(call "$jwt" "$API/repos/$REPO/installation" | jq -r .id)"
  TOKEN="$(call "$jwt" -X POST "$API/app/installations/$inst/access_tokens" | jq -r .token)"
fi

# --- 対象 PR ----------------------------------------------------------
prs="$(call "$TOKEN" "$API/repos/$REPO/pulls?state=open&per_page=100" | jq -r \
  --arg author "$AUTHOR" --arg prefix "$BRANCH_PREFIX" --arg repo "$REPO" --arg only "${PR_NUMBER:-}" '
  .[] | select(.draft == false
               and .user.login == $author
               and (.head.ref | startswith($prefix))
               and .head.repo.full_name == $repo
               and ($only == "" or (.number | tostring) == $only))
      | "\(.number) \(.head.sha)"')"

if [ -z "$prs" ]; then echo "no eligible PRs"; exit 0; fi

Q='query($o:String!,$n:String!,$pr:Int!){repository(owner:$o,name:$n){pullRequest(number:$pr){
  reviewThreads(first:100){pageInfo{hasNextPage} nodes{isResolved}}
  latestReviews(first:50){nodes{state author{login} commit{oid}}}
}}}'

while read -r pr sha; do
  [ -n "$pr" ] || continue

  # 1) check run: 1 件以上、全て完了かつ success/skipped/neutral
  cr="$(call "$TOKEN" "$API/repos/$REPO/commits/$sha/check-runs?per_page=100")"
  verdict="$(jq -r '
    if .total_count == 0 then "no check runs"
    elif .total_count > (.check_runs | length) then "too many check runs"
    elif any(.check_runs[]; .status != "completed"
             or (.conclusion | IN("success","skipped","neutral") | not)) then "checks not green"
    else "ok" end' <<<"$cr")"
  if [ "$verdict" != "ok" ]; then echo "#$pr skip: $verdict"; continue; fi

  # 2) commit status (CodeRabbit 等): 存在する場合は success のみ許可
  st="$(call "$TOKEN" "$API/repos/$REPO/commits/$sha/status")"
  if [ "$(jq '.total_count' <<<"$st")" -gt 0 ] && [ "$(jq -r '.state' <<<"$st")" != "success" ]; then
    echo "#$pr skip: commit status $(jq -r '.state' <<<"$st")"; continue
  fi

  # 3) 未解決スレッド / CHANGES_REQUESTED / 既に approve 済み
  info="$(call "$TOKEN" -X POST "$API/graphql" \
    -d "$(jq -n --arg q "$Q" --arg o "$OWNER" --arg n "$NAME" --argjson pr "$pr" \
          '{query:$q,variables:{o:$o,n:$n,pr:$pr}}')")"
  if jq -e '.errors' <<<"$info" >/dev/null; then echo "#$pr skip: graphql error"; continue; fi
  if [ "$(jq '.data.repository.pullRequest.reviewThreads.pageInfo.hasNextPage' <<<"$info")" = "true" ]; then
    echo "#$pr skip: too many review threads"; continue
  fi
  unresolved="$(jq '[.data.repository.pullRequest.reviewThreads.nodes[] | select(.isResolved == false)] | length' <<<"$info")"
  changes="$(jq '[.data.repository.pullRequest.latestReviews.nodes[] | select(.state == "CHANGES_REQUESTED")] | length' <<<"$info")"
  mine="$(jq --arg s "$SLUG" '[.data.repository.pullRequest.latestReviews.nodes[]
          | select((.author.login == $s or .author.login == ($s + "[bot]"))
                   and .state == "APPROVED")] | map(.commit.oid)' <<<"$info")"
  if [ "$unresolved" -ne 0 ]; then echo "#$pr skip: $unresolved unresolved thread(s)"; continue; fi
  if [ "$changes" -ne 0 ]; then echo "#$pr skip: changes requested"; continue; fi
  if jq -e --arg sha "$sha" 'index($sha) != null' <<<"$mine" >/dev/null; then
    echo "#$pr skip: already approved at $sha"; continue
  fi

  # 4) approve
  if [ "$DRY_RUN" = "1" ]; then
    echo "#$pr DRY_RUN: would approve at $sha"
  else
    call "$TOKEN" -X POST "$API/repos/$REPO/pulls/$pr/reviews" \
      -d "$(jq -n --arg sha "$sha" '{commit_id:$sha,event:"APPROVE",body:"All checks passed and review threads are resolved. Auto-approved."}')" >/dev/null
    echo "#$pr approved at $sha"
  fi
done <<<"$prs"
