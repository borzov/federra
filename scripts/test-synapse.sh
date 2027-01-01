#!/bin/bash
set -euo pipefail
image=matrixdotorg/synapse@sha256:51cd87504ab4e6816d5587f2c75f5a3f7da3af348fa74feaf5003c01906e0d2e
# Space edits, invitation changes and room creation share one burst on this test server.
container=$(docker run --rm -d --tmpfs /data:rw,mode=1777 -p 127.0.0.1::8008 -e SYNAPSE_SERVER_NAME=localhost -e SYNAPSE_REPORT_STATS=no --entrypoint /bin/sh "$image" -c 'cd /data && /start.py generate && printf "\nmax_upload_size: 64M\nroom_list_publication_rules:\n  - {action: allow, alias: \"#federra-club:localhost\"}\nrc_message: {per_second: 0.2, burst_count: 50}\nrc_login:\n  address: {per_second: 0.2, burst_count: 10}\n" >> homeserver.yaml && exec /start.py run')
trap 'docker stop -t 3 "$container" >/dev/null || true' EXIT
ELEMENT_TEST_PORT=$(docker port "$container" 8008/tcp |cut -d: -f2)
for i in {1..40}; do
    if curl -sf "http://127.0.0.1:$ELEMENT_TEST_PORT/health" >/dev/null; then break; fi
    sleep 1
done
curl -fsS "http://127.0.0.1:$ELEMENT_TEST_PORT/health" >/dev/null
ELEMENT_TEST_PASSWORD=$(openssl rand -hex 24)
for user in alice bob charlie dana erin mira iris; do
    printf '%s\n' "$ELEMENT_TEST_PASSWORD" | docker exec -i "$container" sh -c 'read -r pass; register_new_matrix_user -c /data/homeserver.yaml -u "$1" -p "$pass" --no-admin http://127.0.0.1:8008' sh "$user"
done
export ELEMENT_TEST_PORT ELEMENT_TEST_PASSWORD
cargo test --locked --lib -- --ignored --exact tests::synapse::synapse_encrypted_round_trip
docker exec -i "$container" python - <<'PY'
import sqlite3
from pathlib import Path

uploads = [p for p in Path("/data/media_store/local_content").rglob("*") if p.is_file()]
# Only the two public avatars may be stored as unencrypted images.
with sqlite3.connect("file:/data/homeserver.db?mode=ro", uri=True) as db:
    [(avatar,)] = db.execute("SELECT json_extract(json, '$.content.url') FROM event_json JOIN events USING(event_id) WHERE events.type='m.room.avatar'")
    [(profile,)] = db.execute("SELECT DISTINCT json_extract(json, '$.content.avatar_url') FROM event_json JOIN events USING(event_id) WHERE events.type='m.room.member' AND json_extract(json, '$.state_key')='@alice:localhost' AND json_extract(json, '$.content.avatar_url') IS NOT NULL")
[profile_file] = [p for p in uploads if "".join(p.parts[-3:]) == profile.rsplit("/", 1)[1]]
assert profile_file.read_bytes().startswith(b"\x89PNG")
uploads.remove(profile_file)
[avatar_file] = [p for p in uploads if "".join(p.parts[-3:]) == avatar.rsplit("/", 1)[1]]
assert avatar_file.read_bytes().startswith(b"\x89PNG")
uploads.remove(avatar_file)
[large] = [p for p in uploads if p.stat().st_size == 63_769_042]
assert large.read_bytes()[:1024] != b"A" * 1024, "unencrypted large file"
assert len(uploads) == 10, "expected two offline files, document, two forwards, photo, thumbnail, sticker, voice and video"
assert len({p.read_bytes() for p in uploads}) == len(uploads)
assert all(not p.read_bytes().startswith((b"\xff\xd8\xff", b"RIFF", b"\x89PNG", b"\0\0\0\x18ftyp")) for p in uploads)
uploads = [p for p in uploads if p.stat().st_size == len(b"private attachment")]
assert len(uploads) == 3
assert uploads[0].read_bytes() != uploads[1].read_bytes(), "attachment was not re-encrypted"
assert all(b"private attachment" not in p.read_bytes() for p in uploads), "plaintext attachment"

with sqlite3.connect("file:/data/homeserver.db?mode=ro", uri=True) as db:
    counts = dict(db.execute("SELECT type, count(*) FROM events GROUP BY type"))
    assert counts.get("m.room.encrypted") == 26, "expected 24 encrypted events plus the call and decline"
    assert not counts.get("m.rtc.notification") and not counts.get("m.rtc.decline"), "plaintext call event"
    assert counts.get("m.room.pinned_events") == 6, "expected three pins and three unpins"
    assert counts.get("m.reaction") == 2, "expected one reaction per user"
    assert counts.get("m.room.redaction") == 2, "expected message and reaction redactions"
    assert not counts.get("m.sticker")
    assert not counts.get("m.room.message"), "unexpected plaintext event"
    print("Synapse received twenty-six encrypted events and zero plaintext messages.")
PY
cargo test --locked --lib -- --ignored --exact tests::synapse::pairing::contact_verification
cargo test --locked --lib -- --ignored --exact store::accounts::handoff::shared_room
unset ELEMENT_TEST_PASSWORD
