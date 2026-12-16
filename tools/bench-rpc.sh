#!/bin/sh
# Time the core RPC against a repository through the dev bridge (read-only calls).
# Usage: tools/bench-rpc.sh /path/to/repo   (bridge must be running on :7777)
set -eu
REPO="${1:?repo path}"
URL="http://127.0.0.1:${GITOCEAN_BRIDGE_PORT:-7777}/rpc"

t() {
  printf '%-22s' "$1"
  curl -s -o /dev/null -w '%{time_total}s\n' -X POST "$URL" -H 'content-type: application/json' -d "$2"
}

t "open" "{\"method\":\"repo.open\",\"params\":{\"path\":\"$REPO\"}}"
t "status" "{\"method\":\"repo.status\",\"params\":{\"repo\":\"$REPO\"}}"
t "refs" "{\"method\":\"repo.refs\",\"params\":{\"repo\":\"$REPO\"}}"
t "graph page 0 (reset)" "{\"method\":\"repo.graph\",\"params\":{\"repo\":\"$REPO\",\"skip\":0,\"limit\":200,\"reset\":true}}"
t "graph page 1" "{\"method\":\"repo.graph\",\"params\":{\"repo\":\"$REPO\",\"skip\":200,\"limit\":200}}"
ROOT=$(git -C "$REPO" rev-list --max-parents=0 HEAD | tail -1)
t "find root (load all)" "{\"method\":\"repo.graphFind\",\"params\":{\"repo\":\"$REPO\",\"sha\":\"$ROOT\"}}"
curl -s -X POST "$URL" -H 'content-type: application/json' \
  -d "{\"method\":\"repo.graphFind\",\"params\":{\"repo\":\"$REPO\",\"sha\":\"$ROOT\"}}"
echo
t "graph deep page" "{\"method\":\"repo.graph\",\"params\":{\"repo\":\"$REPO\",\"skip\":50000,\"limit\":200}}"
PID=$(pgrep -f 'target/(debug|release)/gitocean-devbridge' | head -1)
ps -o rss= -p "$PID" | awk '{printf "devbridge RSS: %.1f MB\n", $1/1024}'
