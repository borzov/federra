#!/bin/bash
set -euo pipefail
image=matrixdotorg/synapse@sha256:51cd87504ab4e6816d5587f2c75f5a3f7da3af348fa74feaf5003c01906e0d2e
network=$(docker network create "federra-$(openssl rand -hex 8)")
cleanup() {
    for server in ${servers[@]+"${servers[@]}"}; do
        docker rm -f "$server" >/dev/null || true
    done
    docker network rm "$network" >/dev/null
}
trap cleanup EXIT
servers=()
for user in alice bob; do
    server=$(docker run --rm --pull never -d --network "$network" --network-alias "$user.test" \
        --tmpfs /data:rw,mode=1777 -p 127.0.0.1::8008 -e SYNAPSE_SERVER_NAME="$user.test" \
        -e SYNAPSE_REPORT_STATS=no --entrypoint /bin/sh "$image" -ec '
        cd /data
        /start.py generate
        openssl req -x509 -newkey rsa:2048 -nodes -days 1 -subj "/CN=$SYNAPSE_SERVER_NAME" \
            -keyout tls.key -out tls.crt 2>/dev/null
        chown 991:991 tls.key
        python - <<"PY"
import yaml
with open("homeserver.yaml") as f:
    config = yaml.safe_load(f)
config["listeners"].append(dict(port=8448, tls=True, type="http", resources=[dict(names=["federation"])]))
config.update(tls_certificate_path="/data/tls.crt", tls_private_key_path="/data/tls.key",
              federation_verify_certificates=False, federation_domain_whitelist=["alice.test", "bob.test"],
              ip_range_blacklist=[], trusted_key_servers=[])
with open("homeserver.yaml", "w") as f:
    yaml.safe_dump(config, f)
PY
        exec /start.py run')
    servers+=("$server")
done

FEDERATION_PASSWORD=$(openssl rand -hex 24)
export FEDERATION_PASSWORD
ports=()
for server in "${servers[@]}"; do
    port=$(docker port "$server" 8008/tcp | cut -d: -f2)
    ports+=("$port")
    for i in {1..40}; do
        if curl -sf "http://127.0.0.1:$port/health" >/dev/null; then break; fi
        sleep 1
    done
    curl -fsS "http://127.0.0.1:$port/health" >/dev/null
    printf '%s\n' "$FEDERATION_PASSWORD" | docker exec -i "$server" sh -ec '
        read -r pass
        register_new_matrix_user -c /data/homeserver.yaml -u "${SYNAPSE_SERVER_NAME%.test}" \
            -p "$pass" --no-admin http://127.0.0.1:8008'
done
export ALICE_PORT=${ports[0]} BOB_PORT=${ports[1]} BOB_SERVER=${servers[1]}
cargo test --locked --lib -- --ignored --exact tests::federation::encrypted_round_trip
unset FEDERATION_PASSWORD
for server in "${servers[@]}"; do
    docker exec -i "$server" python - <<'PY'
import sqlite3
from pathlib import Path

with sqlite3.connect("file:/data/homeserver.db?mode=ro", uri=True) as db:
    counts = dict(db.execute("SELECT type, count(*) FROM events GROUP BY type"))
    assert counts.get("m.room.encrypted") == 5
    assert not counts.get("m.room.message")
[upload] = [p for p in Path("/data/media_store/local_content").rglob("*") if p.is_file()]
assert b"private attachment" not in upload.read_bytes()
PY
done
