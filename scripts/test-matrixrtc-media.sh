#!/bin/bash
set +x +a
set -euo pipefail
unset ELEMENT_TEST_PASSWORD key secret
umask 077
if [[ ${1:-} == --native-direct || ${1:-} == --native-federated || ${1:-} == --native-desktop || ${1:-} == --native-group || ${1:-} == --native-openid ]]; then
    [[ $(uname -s) == Darwin ]] || exit 2
    cargo build --locked --features desktop-tests --bin federra
    users=(native peer)
    if [[ $1 == --native-group ]]; then users+=(third); fi
elif [[ ${1:-} == --native-sticky ]]; then
    [[ $(uname -s) == Darwin && -x ${FEDERRA_AUDIO_PROBE:-} ]] || exit 2
    users=(native peer)
elif [[ ${1:-} == --native-membership ]]; then
    [[ $(uname -s) == Darwin ]] || exit 2
    users=(native peer third)
elif [[ ${1:-} == --native-element ]]; then
    [[ $(uname -s) == Darwin && -x ${FEDERRA_AUDIO_PROBE:-} ]] || exit 2
    archive=${ELEMENT_CALL_STANDALONE_ARCHIVE:?Set ELEMENT_CALL_STANDALONE_ARCHIVE to element-call-0.30.2.tar.gz}
    digest=$(shasum -a 256 < "$archive")
    [[ ${digest%% *} == 86cca05e360da8028a9261c788b641272b3dda227a2748ebf72042d952dac8f3 ]] || {
        echo "Unexpected standalone Element Call archive" >&2
        exit 2
    }
    node -e 'require("playwright-core")'
    users=(native erin)
elif [[ ${1:-} == --native-audio ]]; then
    [[ $(uname -s) == Darwin && -x ${FEDERRA_AUDIO_PROBE:-} && -d ${ELEMENT_WEB_DIR:-} ]] || exit 2
    node -e 'require("playwright-core")'
    users=(native erin)
else
    export ELEMENT_CALL_ARCHIVE="${ELEMENT_CALL_ARCHIVE:?Set ELEMENT_CALL_ARCHIVE to the official embedded release archive}"
    cargo test --locked --lib calls::element::check_element_release -- --ignored --exact
    node -e 'require("playwright-core")'
    users=(alex blair cleo)
    if [[ -n ${ELEMENT_WEB_DIR:-} ]]; then users+=(drew erin fran); fi
fi
work=$(mktemp -d "${TMPDIR:-/tmp}/federra-rtc.XXXXXXXXXXXXXXXX")
label="org.federra.matrixrtc=${work##*/}"
test_pid=
cleanup() {
    local status=$? ids id
    trap - EXIT
    trap '' INT TERM HUP
    set +e
    if [[ -n "$test_pid" ]]; then
        kill -TERM -- "-$test_pid" 2>/dev/null
        for i in {1..20}; do
            kill -0 -- "-$test_pid" 2>/dev/null || break
            sleep 0.1
        done
        kill -KILL -- "-$test_pid" 2>/dev/null
        wait "$test_pid" 2>/dev/null
    fi
    ids=$(docker ps -aq --no-trunc --filter "label=$label") || status=1
    for id in $ids; do
        docker rm -f "$id" >/dev/null || status=1
    done
    ids=$(docker network ls -q --no-trunc --filter "label=$label") || status=1
    for id in $ids; do
        docker network rm "$id" >/dev/null || status=1
    done
    rm -f "$work/live.env" "$work/live.yaml" "$work/live2.yaml" "$work/input.wav" || status=1
    rm -rf "$work/element" || status=1
    rmdir "$work" || status=1
    exit "$status"
}
trap cleanup EXIT
trap 'exit 143' TERM
trap 'exit 130' INT
trap 'exit 129' HUP
chmod 700 "$work"
network=$(docker network create --label "$label" "federra-rtc-${work##*/}")
sticky=true
if [[ ${1:-} == --native-direct ]]; then sticky=false; fi
ELEMENT_TEST_PASSWORD=$(openssl rand -hex 22)
start_rtc_server() {
local server=$1 port=$2 config=$3 mode=$4
shift 4
local jwt=$((port+1)) ws=$((port+2)) tcp=$((port+3)) udp=$((port+4))
local federation="" alias=()
if [[ $mode == --native-federated ]]; then
    alias=(--network-alias "$server")
    federation="federation_verify_certificates: false
federation_domain_whitelist: [alice.test, bob.test]
ip_range_blacklist: []
trusted_key_servers: []
public_baseurl: http://127.0.0.1:$port/
extra_well_known_client_content:
  m.rtc_foci:
    - {type: livekit, livekit_service_url: http://localhost:$jwt}"
fi
hs=$(docker run --label "$label" --log-driver none --network "$network" --rm -d --tmpfs /data:rw,mode=1777 ${alias[@]+"${alias[@]}"} \
    -p "127.0.0.1:$port:8008" -p "127.0.0.1:$jwt:8080" -p "127.0.0.1:$ws:$ws" \
    -p "127.0.0.1:$tcp:$tcp" -p "127.0.0.1:$udp:$udp/udp" -e SYNAPSE_SERVER_NAME="$server" -e SYNAPSE_REPORT_STATS=no --entrypoint sh matrixdotorg/synapse@sha256:51cd87504ab4e6816d5587f2c75f5a3f7da3af348fa74feaf5003c01906e0d2e -c 'cd /data && /start.py generate >/dev/null && openssl req -x509 -newkey rsa:2048 -nodes -subj /CN=localhost -keyout key.pem -out cert.pem -days 1 2>/dev/null && cat >>homeserver.yaml <<EOF

'"$federation"'
tls_certificate_path: /data/cert.pem
tls_private_key_path: /data/key.pem
listeners:
  - {port: 8448, type: http, tls: true, resources: [{names: [federation]}]}
  - {port: 8008, type: http, resources: [{names: [client, federation]}]}
experimental_features: {msc4354_enabled: '"$sticky"', msc3266_enabled: true, msc4143_enabled: true, msc4222_enabled: true}
max_event_delay_duration: 24h
rc_message: {per_second: 5, burst_count: 100}
rc_delayed_event_mgmt: {per_second: 5, burst_count: 50}
rc_login:
  address: {per_second: 2, burst_count: 50}
matrix_rtc:
  transports:
    - {type: livekit, livekit_service_url: "http://localhost:'"$jwt"'"}
EOF
chown -R 991:991 /data && exec /start.py run')
for i in {1..35};do if curl -sf "http://localhost:$port/health" >/dev/null;then break;fi;sleep 1;done
curl -fsS "http://localhost:$port/health" >/dev/null
for name in "$@"; do
    printf '%s\n' "$ELEMENT_TEST_PASSWORD" | docker exec -i "$hs" register_new_matrix_user \
        -c /data/homeserver.yaml -u "$name" --password-file /dev/stdin --no-admin http://localhost:8008 >/dev/null 2>&1
done
if [[ $mode == --native-openid || ( $mode == --native-federated && $server == bob.test && ${FEDERRA_TEST_SFU_FAILURE:-} == 1 ) ]]; then
    status=401
    if [[ $mode == --native-federated ]]; then status=503; fi
    docker exec -d "$hs" python3 -c '
import sys
from http.server import BaseHTTPRequestHandler, HTTPServer

class Refuse(BaseHTTPRequestHandler):
    def log_message(self, *args):
        pass

    def do_POST(self):
        self.rfile.read(int(self.headers["Content-Length"]))
        self.send_response(int(sys.argv[1]) if self.path == "/sfu/get" else 404)
        self.end_headers()

HTTPServer(("", 8080), Refuse).serve_forever()' "$status"
else
    key=$(openssl rand -hex 10)
    secret=$(openssl rand -hex 28)
    printf 'LIVEKIT_KEY=%s\nLIVEKIT_SECRET=%s\n' "$key" "$secret" >"$work/live.env"
    printf 'port: %s\nrtc:\n  node_ip: 127.0.0.1\n  tcp_port: %s\n  udp_port: %s\n  use_external_ip: false\n  enable_loopback_candidate: false\nroom:\n  auto_create: false\nkeys:\n  %s: %s\n' "$ws" "$tcp" "$udp" "$key" "$secret" >"$work/$config"
    docker run --label "$label" --log-driver none -d --rm --network "container:$hs" -v "$work/$config:/etc/live.yaml:ro" livekit/livekit-server@sha256:d8b1107d9234af8c84f5f219e02401fc176023a3564dab1550c6d14befa596de --config /etc/live.yaml >/dev/null 2>&1
    docker run --label "$label" --log-driver none -d --rm --network "container:$hs" --env-file "$work/live.env" -e LIVEKIT_URL="ws://localhost:$ws" -e LIVEKIT_FULL_ACCESS_HOMESERVERS="$server" -e LIVEKIT_INSECURE_SKIP_VERIFY_TLS=YES_I_KNOW_WHAT_I_AM_DOING ghcr.io/element-hq/lk-jwt-service@sha256:6beec945a59b9b8b02161d29884abc2c1e5af9a376c1a2ccabbec3e26b07cf0c >/dev/null 2>&1
    unset key secret
    rm -f "$work/live.env"
fi

}
if [[ ${1:-} == --native-federated ]]; then
    sticky=false
    start_rtc_server alice.test 18708 live.yaml "$1" native
    start_rtc_server bob.test 18718 live2.yaml "$1" peer
else
    start_rtc_server localhost:8448 18708 live.yaml "${1:-}" "${users[@]}"
fi

# Run each test in its own process group so TERM also stops its children.
run_media_test() {
    local status=0
    cargo test --locked --lib -- --list --exact "tests::synapse::$1" | grep -Fx "tests::synapse::$1: test" >/dev/null
    set -m
    ELEMENT_TEST_PASSWORD="$ELEMENT_TEST_PASSWORD" cargo test --locked --lib "tests::synapse::$1" -- --ignored --exact --nocapture > >(awk '
        /^(incoming|outgoing|group) receiver [012] \{"audio":\[[0-9,]+\],"video":\[[0-9,]+\]\}$/ {print}
        /^(AssertionError|Error|TimeoutError|TypeError) matrixrtc-[a-z]+.cjs:[0-9]+$/ {print}
        /^thread .* panicked at src\/tests\/synapse.rs:[0-9:]+:$/ {print "failure at", $NF; fflush()}
        /^called .* value: (Forbidden|OpenId|Transport|Sfu)$/ {print "failure", $NF}
        /^test result: ok. [0-9]+ passed/ {print "passed", $4}
        /^audio (auth|start|local|remote|publish|heard|sample|changes|screen|share|unshare|window|reconnect|cancel|stop|member|key|sent) -?[0-9]+$/ {print; fflush()}
        /^stopped receiver 1 video 0$/ {print}
    ') 2>&1 &
    test_pid=$!
    set +m
    wait "$test_pid" || status=$?
    test_pid=
    if (( status != 0 )); then
        echo "$1 failed (exit $status)" >&2
        return "$status"
    fi
    echo "$1 completed"
}
if [[ ${1:-} == --native-direct || ${1:-} == --native-federated || ${1:-} == --native-desktop || ${1:-} == --native-group || ${1:-} == --native-openid ]]; then
    set -m
    printf '%s\n' "$ELEMENT_TEST_PASSWORD" | python3 scripts/matrixrtc-window.py "${CARGO_TARGET_DIR:-target}/debug/federra" "$1" &
    test_pid=$!
    wait "$test_pid"
    set +m
    test_pid=
    exit 0
elif [[ ${1:-} == --native-membership ]]; then
    run_media_test matrix_rtc_native_membership
    exit 0
elif [[ ${1:-} == --native-sticky ]]; then
    run_media_test matrix_rtc_native_sticky
    exit 0
elif [[ ${1:-} == --native-element ]]; then
    export ELEMENT_CALL_DIR="$work/element" ELEMENT_TONE="$work/input.wav"
    mkdir "$ELEMENT_CALL_DIR"
    tar -xzf "$archive" -C "$ELEMENT_CALL_DIR" --strip-components 1
    python3 - "$ELEMENT_TONE" <<'PYTHON'
import math, struct, sys, wave
with wave.open(sys.argv[1], "wb") as tone:
    tone.setparams((1, 2, 48000, 0, "NONE", ""))
    tone.writeframes(b"".join(struct.pack("<h", round(8000 * math.sin(2 * math.pi * 700 * i / 48000))) for i in range(48000)))
PYTHON
    run_media_test matrix_rtc_native_element
    exit 0
elif [[ ${1:-} == --native-audio ]]; then
    run_media_test matrix_rtc_native_audio
    exit 0
fi
run_media_test matrix_rtc_media
if [[ -n ${ELEMENT_WEB_DIR:-} ]]; then
    run_media_test matrix_rtc_element_web
fi
