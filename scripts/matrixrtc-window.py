"""Drive two local macOS clients. Never print child output or login credentials."""
import os
import re
import plistlib
import select
import shutil
import subprocess
import sys
import tempfile
import time


def expect(client, operation, reply=b"lab ok"):
    line = client.stdout.readline().strip() if select.select([client.stdout], [], [], 50)[0] else b""
    if operation == "shared" and re.fullmatch(rb"share [0-9]{1,6} [0-9]{1,6} 0", line):
        print("Window frames, changes, decoy hits", *line.decode().split()[1:], flush=True)
        return
    if operation == "video" and re.fullmatch(rb"media [0-9]{1,6} [0-9]{1,6} [0-9]{1,6}", line):
        print("Decoded frames, pattern changes, tone blocks", *line.decode().split()[1:], flush=True)
        return
    if line != reply:
        raise SystemExit(f"Window lab failed during {operation}")
    print("Window lab passed", operation, flush=True)


def send(client, operation):
    client.stdin.write(operation.encode() + b"\n")
    client.stdin.flush()
    expect(client, operation)


def main():
    password = sys.stdin.buffer.readline()
    clients = []
    with tempfile.TemporaryDirectory() as tmp:
        try:
            for user in ("native", "peer"):
                # Separate application identities avoid SCStream error -3805 on the second sender.
                contents = os.path.join(tmp, user + ".app", "Contents")
                folder = os.path.join(contents, "MacOS")
                os.makedirs(folder)
                path = shutil.copy2(sys.argv[1], os.path.join(folder, user))
                with open(os.path.join(contents, "Info.plist"), "wb") as stream:
                    plistlib.dump(dict(CFBundleIdentifier="org.example.windowlab." + user,
                                       CFBundleExecutable=user, CFBundlePackageType="APPL", CFBundleName=user), stream)
                client = subprocess.Popen([path, "--matrixrtc-window-test", user], stdin=subprocess.PIPE,
                                          stdout=subprocess.PIPE, stderr=subprocess.DEVNULL,
                                          env=dict(os.environ, TMPDIR=tmp + "/"))
                clients.append(client)
                client.stdin.write(password)
                client.stdin.flush()
                expect(client, "login", b"lab ready")
            del password
            first, second = clients
            send(first, "denied")
            send(first, "create")
            send(second, "join")
            time.sleep(1)
            send(first, "abort")
            send(first, "ended")
            for caller, callee in [(first, second), (second, first)]:
                send(caller, "dial")
                send(callee, "answer")
                for client in (caller, callee):
                    send(client, "active")
                    send(client, "no-video")
                    send(client, "audio")
                    send(client, "restore")
                    send(client, "no-share")
                if caller == first:
                    send(callee, "share")
                    send(caller, "shared")
                    send(callee, "unpublish")
                    send(caller, "no-share")
                send(caller, "share")
                send(callee, "shared")
                send(caller, "close-source")
                send(callee, "no-share")
                send(callee, "audio")
                for sender, receiver in ((caller, callee), (callee, caller)):
                    send(sender, "camera-wait")
                    send(sender, "mute")
                    send(receiver, "silence")
                    send(sender, "unmute")
                    send(receiver, "audio")
                    send(sender, "camera-resume")
                for client in (caller, callee):
                    send(client, "video")
                send(callee, "share-wait")
                send(callee, "camera")
                send(caller, "no-video")
                send(callee, "share-resume")
                send(callee, "camera")
                send(caller, "shared")
                for client in (caller, callee):
                    send(client, "video")
                send(callee, "stop-share" if caller == first else "revoke")
                send(caller, "no-share")
                send(caller, "video")
                for sender, receiver in ((caller, callee), (callee, caller)):
                    send(sender, "camera")
                    send(receiver, "no-video")
                    send(receiver, "audio")
                send(caller, "share")
                send(callee, "shared")
                send(caller, "close" if caller == first else "end")
                send(caller, "ended")
                send(callee, "ended")
            send(first, "dial-video")
            send(second, "answer-audio")
            send(first, "active")
            send(second, "active")
            send(second, "remote-only")
            send(first, "no-video")
            send(first, "audio")
            send(first, "cancel-switch")
            send(first, "share")
            send(second, "shared")
            for client, action in [(first, "lock"), (second, "logout")]:
                client.stdin.write(action.encode() + b"\n")
                client.stdin.flush()
            expect(first, "lock")
            expect(second, "logout")
            send(first, "ended")
            send(second, "ended")
            for client in clients:
                client.stdin.write(b"quit\n")
                client.stdin.flush()
                if client.wait(timeout=10):
                    raise SystemExit("Window lab failed during shutdown")
        finally:
            for client in clients:
                if client.poll() is None:
                    client.kill()
                client.wait()


if __name__ == "__main__":
    main()
