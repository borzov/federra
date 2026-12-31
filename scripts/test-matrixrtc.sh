#!/bin/bash
set +x +a
set -euo pipefail
unset ELEMENT_TEST_PASSWORD
# Only test discovery and the SDK bridge. No microphone or real media service.
image=matrixdotorg/synapse@sha256:51cd87504ab4e6816d5587f2c75f5a3f7da3af348fa74feaf5003c01906e0d2e
container=$(docker run --rm -d --tmpfs /data:rw,mode=1777 -p 127.0.0.1::8008 \
    -e SYNAPSE_SERVER_NAME=localhost -e SYNAPSE_REPORT_STATS=no --entrypoint sh "$image" -c '
    cd /data && /start.py generate && cat >>homeserver.yaml <<EOF

experimental_features:
  msc4143_enabled: true
max_event_delay_duration: 24h
matrix_rtc:
  transports:
    - type: livekit
      livekit_service_url: https://rtc.invalid
EOF
    exec /start.py run')
trap 'docker stop -t 3 "$container" >/dev/null || true' EXIT
ELEMENT_TEST_PORT=$(docker port "$container" 8008/tcp | cut -d: -f2)
for i in {1..40}; do
    if curl -sf "http://127.0.0.1:$ELEMENT_TEST_PORT/health" >/dev/null; then break; fi
    sleep 1
done
curl -fsS "http://127.0.0.1:$ELEMENT_TEST_PORT/health" >/dev/null
ELEMENT_TEST_PASSWORD=$(openssl rand -hex 24)
printf '%s\n' "$ELEMENT_TEST_PASSWORD" | docker exec -i "$container" register_new_matrix_user -c /data/homeserver.yaml -u caller --password-file /dev/stdin --no-admin http://127.0.0.1:8008 >/dev/null 2>&1
export ELEMENT_TEST_PASSWORD ELEMENT_TEST_PORT
output=$(cargo test --locked --lib -- --ignored --exact tests::synapse::matrix_rtc --format terse) || exit 1
printf '%s\n' "$output"
grep -q '^test result: ok. 1 passed;' <<< "$output"
