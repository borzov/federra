#!/bin/bash
set -euo pipefail
umask 077
export ELEMENT_CALL_ARCHIVE="${ELEMENT_CALL_ARCHIVE:?Set ELEMENT_CALL_ARCHIVE to the official embedded release archive}"
cargo test --locked --lib calls::element::check_element_release -- --ignored --exact
node -e 'require("playwright-core")'
work=$(mktemp -d)
network=$(docker network create "federra-rtc-${work##*/}")
cleanup() {
    for service in jwt lk hs; do
        if [[ -s "$work/$service" ]]; then docker stop -t 3 "$(cat "$work/$service")" >/dev/null || true; fi
    done
    rm -f "$work"/{jwt,lk,hs,live.env,live.yaml}
    docker network rm "$network" >/dev/null
    rmdir "$work"
}
trap cleanup EXIT
hs=$(docker run --network "$network" --rm -d --tmpfs /data:rw,mode=1777 -p 127.0.0.1:18708:8008 -p 127.0.0.1:18709:8080 -p 127.0.0.1:18710:18710 -p 127.0.0.1:18711:18711 -p 127.0.0.1:18712:18712/udp -e SYNAPSE_SERVER_NAME=localhost:8448 -e SYNAPSE_REPORT_STATS=no --entrypoint sh matrixdotorg/synapse@sha256:51cd87504ab4e6816d5587f2c75f5a3f7da3af348fa74feaf5003c01906e0d2e -c 'cd /data && /start.py generate >/dev/null && openssl req -x509 -newkey rsa:2048 -nodes -subj /CN=localhost -keyout key.pem -out cert.pem -days 1 2>/dev/null && cat >>homeserver.yaml <<EOF

tls_certificate_path: /data/cert.pem
tls_private_key_path: /data/key.pem
listeners:
  - {port: 8448, type: http, tls: true, resources: [{names: [federation]}]}
  - {port: 8008, type: http, resources: [{names: [client, federation]}]}
experimental_features: {msc3266_enabled: true, msc4143_enabled: true, msc4222_enabled: true}
max_event_delay_duration: 24h
rc_message: {per_second: 5, burst_count: 100}
rc_delayed_event_mgmt: {per_second: 5, burst_count: 50}
rc_login:
  address: {per_second: 2, burst_count: 50}
matrix_rtc:
  transports:
    - {type: livekit, livekit_service_url: "http://localhost:18709"}
EOF
chown -R 991:991 /data && exec /start.py run')
echo "$hs" >"$work/hs"
for i in {1..35};do if curl -sf http://localhost:18708/health >/dev/null;then break;fi;sleep 1;done
curl -fsS http://localhost:18708/health
ELEMENT_TEST_PASSWORD=$(openssl rand -hex 22)
users=(alex blair cleo)
if [[ -n ${ELEMENT_WEB_DIR:-} ]]; then users+=(drew erin fran); fi
for name in "${users[@]}"; do
 docker exec -i "$hs" sh -c 'read -r pass;register_new_matrix_user -c /data/homeserver.yaml -u "$1" -p "$pass" --no-admin http://localhost:8008' sh "$name" <<<"$ELEMENT_TEST_PASSWORD" >/dev/null
done
export ELEMENT_TEST_PASSWORD
(
cd "$work"
key=$(openssl rand -hex 10)
secret=$(openssl rand -hex 28)
printf 'LIVEKIT_KEY=%s\nLIVEKIT_SECRET=%s\n' "$key" "$secret" > live.env
printf 'port: 18710\nrtc:\n  node_ip: 127.0.0.1\n  tcp_port: 18711\n  udp_port: 18712\n  use_external_ip: false\n  enable_loopback_candidate: false\nroom:\n  auto_create: false\nkeys:\n  %s: %s\n' "$key" "$secret" >live.yaml
docker run -d --rm --network "container:$hs" -v "$PWD/live.yaml:/etc/live.yaml:ro" livekit/livekit-server@sha256:d8b1107d9234af8c84f5f219e02401fc176023a3564dab1550c6d14befa596de --config /etc/live.yaml >lk
docker run -d --rm --network "container:$hs" --env-file live.env -e LIVEKIT_URL=ws://localhost:18710 -e LIVEKIT_FULL_ACCESS_HOMESERVERS=localhost:8448 -e LIVEKIT_INSECURE_SKIP_VERIFY_TLS=YES_I_KNOW_WHAT_I_AM_DOING ghcr.io/element-hq/lk-jwt-service@sha256:6beec945a59b9b8b02161d29884abc2c1e5af9a376c1a2ccabbec3e26b07cf0c >jwt
)
cargo test --locked --lib tests::synapse::matrix_rtc_media -- --ignored --exact --nocapture
if [[ -n ${ELEMENT_WEB_DIR:-} ]]; then
    cargo test --locked --lib tests::synapse::matrix_rtc_element_web -- --ignored --exact --nocapture
fi
