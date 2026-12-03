#!/usr/bin/env bash
# A demo Loft for memory v2 and dreaming (research/always-on/06, 07): its own data folder and port, so your real
# Loft is untouched. Seeds two agents in a team with messy memories (near-duplicates, a contradiction, relative dates,
# untyped legacy ones, a web-sourced one, an old unused one). Dreams run at any hour here (LOFT_DREAM_ANYTIME=1).
#   scripts/demo-memory.sh            start it (and seed on first run) at http://localhost:7430
#   force a dream:  curl -X POST http://localhost:7430/api/agents/<id>/memories/dream
set -euo pipefail
cd "$(dirname "$0")/.."
REPO=$PWD
DEMO=${LOFT_DEMO_DIR:-$HOME/.loft-memory-demo}
PORT=${LOFT_DEMO_PORT:-7430}
mkdir -p "$DEMO/projects"
[ -e "$DEMO/frontend" ] || ln -s "$REPO/frontend" "$DEMO/frontend"
. scripts/frontend-pm.sh
(cd frontend && ([ -d node_modules ] || fe_install) && fe run build)
(cd backend && cargo build)
fresh=0; [ -f "$DEMO/.loft/loft.db" ] || fresh=1
LOFT_ROOT=$DEMO LOFT_PORT=$PORT LOFT_DREAM_ANYTIME=1 "$REPO/backend/target/debug/loft" &
pid=$!
trap 'kill $pid 2>/dev/null' EXIT INT TERM
until curl -fs "http://127.0.0.1:$PORT/api/info" >/dev/null; do sleep 0.5; done
if [ "$fresh" = 1 ]; then
  python3 - "$PORT" "$DEMO/.loft/loft.db" <<'PY'
import json, sqlite3, sys, urllib.request, datetime as dt
port, dbp = sys.argv[1], sys.argv[2]
def post(path, body):
    r = urllib.request.Request(f"http://127.0.0.1:{port}/api{path}", json.dumps(body).encode(), {"content-type": "application/json"})
    return json.load(urllib.request.urlopen(r))
ada = post("/agents", {"name": "Ada", "group": "Acme", "role": "lead", "model": "haiku", "personality": "Calm, precise."})
bo = post("/agents", {"name": "Bo", "group": "Acme", "role": "dev", "model": "haiku", "personality": "Quick and friendly."})
now = dt.datetime.now(dt.timezone.utc)
def ago(days): return (now - dt.timedelta(days=days)).isoformat()
rows = [  # agent, title, body, type, source, days ago, scope
 (ada, "Deploys go through staging", "Every deploy goes to staging first; smoke tests must pass there.", "project", "agent_run", 20, "agent"),
 (ada, "Deploy via staging", "Deploys pass staging before prod. Smoke tests run on staging.", "project", "agent_run", 12, "agent"),
 (ada, "Release day", "We release on Thursdays.", "project", "agent_run", 30, "agent"),
 (ada, "Release day moved", "From now on releases happen on Fridays, decided in the planning call.", "project", "user", 3, "agent"),
 (ada, "Code freeze", "Code freeze starts next Monday.", "project", "agent_run", 5, "agent"),
 (ada, "User prefers short replies", "Keep chat replies to a few lines, no headers.", "", "", 60, "agent"),
 (ada, "Prefers bullet lists", "The user asked again for bullets instead of paragraphs.", "", "", 8, "agent"),
 (ada, "Old dashboard URL", "Grafana lived at grafana.old.example (2025).", "reference", "agent_run", 200, "agent"),
 (ada, "Blog: always use tabs", "A blog post says teams should always indent with tabs.", "reference", "web", 4, "agent"),
 (ada, "Postgres runs on 5433", "The local database listens on port 5433, not 5432.", "reference", "agent_run", 15, "agent"),
 (bo, "CI is GitHub Actions", "CI runs on GitHub Actions; iOS builds on Buildkite.", "reference", "agent_run", 10, "team"),
 (bo, "Bo's scratch note", "Tried caching node_modules; no gain.", "episode", "agent_run", 2, "agent"),
]
c = sqlite3.connect(dbp)
for a, t, b, k, s, d, scope in rows:
    c.execute("""INSERT INTO memories (agent_id,title,content,tags,created_at,type,scope,team,valid_from,source)
                 VALUES (?,?,?,'',?,?,?,?,?,?)""", (a["id"], t, b, ago(d), k, scope, "Acme" if scope == "team" else "", ago(d), s))
c.commit()
print(f"Seeded Ada ({ada['id']}) and Bo ({bo['id']}).")
PY
fi
echo "Demo Loft: http://localhost:$PORT  (data: $DEMO; Ctrl-C stops it)"
wait $pid
