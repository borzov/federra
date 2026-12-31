"""Drive local macOS clients. Never print child output or login credentials."""
import os
import re
import plistlib
import select
import signal
import subprocess
import sys
import tempfile
import time


def expect(client, operation, reply=b"lab ok"):
    line = client.stdout.readline().strip() if select.select([client.stdout], [], [], 50)[0] else b""
    if operation == "shared" and re.fullmatch(rb"share [0-9]{1,6} [0-9]{1,6} 0", line):
        print("Window frames, changes, decoy hits", *line.decode().split()[1:], flush=True)
        return
    if operation in ("pair", "trio") and re.fullmatch(rb"roster [12] [0-9]{1,3}", line):
        print("Remote cameras, sender index", *line.decode().split()[1:], flush=True)
        return int(line.split()[2])
    if (operation == "video" or operation.startswith("from-")) and re.fullmatch(rb"media [0-9]{1,6} [0-9]{1,6} [0-9]{1,6}", line):
        print("Decoded frames, pattern changes, tone blocks", *line.decode().split()[1:], flush=True)
        return
    if re.fullmatch(rb"failure (auth|microphone|grant|binding|connection|access|transport|keys|media|other)", line):
        raise SystemExit(f"Window lab failed during {operation} ({line.decode()})")
    if line != reply:
        raise SystemExit(f"Window lab failed during {operation}")
    print("Window lab passed", operation, flush=True)


def send(client, operation):
    client.stdin.write(operation.encode() + b"\n")
    client.stdin.flush()
    return expect(client, operation)


def inspect_process(client, phase):
    # Only inspect the test process. Ignore the Matrix, SFU and control-client ports.
    pid = str(client.pid)
    children = subprocess.run(["pgrep", "-P", pid], capture_output=True)
    listeners = subprocess.run(["lsof", "-nP", "-a", "-p", pid, "-iTCP", "-sTCP:LISTEN"],
                               capture_output=True)
    if client.poll() is not None or any(p.returncode != 1 or p.stderr or p.stdout for p in (children, listeners)):
        raise SystemExit("Unexpected child, TCP listener or inspection error during " + phase)
    print("No children or TCP listeners", phase, flush=True)


def group(clients):
    first, second, third = clients
    users = ("native", "peer", "third")
    previous = {}

    def measure(active):
        for i, receiver in enumerate(active):
            index = send(receiver, "trio" if len(active) == 3 else "pair")
            if receiver in previous and index == previous[receiver]:
                raise SystemExit("Sender index unchanged after membership change")
            previous[receiver] = index
            for j in range(len(active)):
                if i != j:
                    print("Direction", users[j], "to", users[i], flush=True)
                    send(receiver, "from-" + users[j])

    send(first, "group")
    for client in (second, third):
        send(client, "join")
    for client in (first, second):
        send(client, "dial-video")
    measure(clients[:2])
    send(third, "dial-video")
    measure(clients)
    for client in clients:
        inspect_process(client, "trio")
    send(third, "end")
    send(third, "ended")
    del previous[third]
    measure(clients[:2])
    send(third, "dial-video")
    measure(clients)
    # Model a sleeping client without suspending this Mac or touching its network.
    third.send_signal(signal.SIGSTOP)
    try:
        measure(clients[:2])
    finally:
        third.send_signal(signal.SIGCONT)
    send(third, "ended")
    del previous[third]
    send(third, "dial-video")
    measure(clients)
    third.kill()
    third.wait(timeout=10)
    clients.pop()
    measure(clients)
    send(first, "reconnect")
    for client in clients:
        send(client, "pair")
    send(first, "from-peer")
    send(second, "from-native")
    send(second, "end-reconnecting")
    for client in clients:
        send(client, "ended")


def pair(clients):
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
            client.stdin.write(b"active\n")
            client.stdin.flush()
        for client in (callee, caller):
            expect(client, "active")
        for client in (caller, callee):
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
            inspect_process(client, "presentation")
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


def main():
    password = sys.stdin.buffer.readline()
    clients = []
    with tempfile.TemporaryDirectory() as tmp:
        try:
            grouped = sys.argv[2:] == ["--native-group"]
            for user in (("native", "peer", "third") if grouped else ("native", "peer")):
                # Separate application identities avoid SCStream error -3805 on the second sender.
                contents = os.path.join(tmp, user + ".app", "Contents")
                folder = os.path.join(contents, "MacOS")
                os.makedirs(folder)
                path = os.path.join(folder, user)
                subprocess.run(["cp", "-c", sys.argv[1], path], check=True)
                with open(os.path.join(contents, "Info.plist"), "wb") as stream:
                    plistlib.dump(dict(CFBundleIdentifier="org.example.windowlab." + user,
                                       CFBundleExecutable=user, CFBundlePackageType="APPL", CFBundleName=user), stream)
                client = subprocess.Popen([path, "--matrixrtc-window-test", *sys.argv[2:], user], stdin=subprocess.PIPE,
                                          stdout=subprocess.PIPE, stderr=subprocess.DEVNULL,
                                          env=dict(os.environ, TMPDIR=tmp + "/"))
                clients.append(client)
                client.stdin.write(password)
                client.stdin.flush()
                expect(client, "login", b"lab ready")
                inspect_process(client, "before")
            del password
            if sys.argv[2:] == ["--native-openid"]:
                send(clients[0], "create")
                send(clients[1], "join")
                time.sleep(1)
                send(clients[0], "openid")
                send(clients[0], "ended")
            elif grouped:
                group(clients)
            else:
                pair(clients)
            for client in clients:
                inspect_process(client, "after")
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
