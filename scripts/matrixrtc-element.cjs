// Exercise a real Element Web bundle in an isolated browser. Never log URLs, credentials or payloads.
const assert = require("node:assert/strict");
const { spawn } = require("node:child_process");
const { createInterface } = require("node:readline");
const { assertMedia, newPage, open, reader, launch, wait } = require("./matrixrtc-media.cjs");

async function element(browser, password, port) {
    const page = await newPage(browser, process.argv[2] === "native" ? syntheticAudio : syntheticScreen);
    const base = "http://localhost:" + port;

    await page.route(base + "/**", route => {
        const { pathname } = new URL(route.request().url());
        if (pathname.startsWith("/config")) return route.fulfill({ json: {
            default_server_config: { "m.homeserver": { base_url: "http://localhost:18708", server_name: "localhost:8448" } },
            disable_custom_urls: true, disable_guests: true, default_country_code: "GB",
            element_call: { url: base + "/widgets/element-call/" }
        }});
        return route.continue();
    });
    await page.goto(base + "/#/login");
    await page.locator("input[type=password]").waitFor();
    await page.locator("input:not([type=password]):visible").first().fill("erin");
    const field = page.locator("input[type=password]");
    await field.fill(password);
    await field.press("Enter");
    return page;
}

async function enter(page, id) {
    await page.waitForFunction(id => window.mxMatrixClientPeg?.get()?.getRoom(id)?.getMyMembership() === "invite", id);
    await page.getByText("Dismiss", { exact: true }).first().click({ timeout: 2000 }).catch(() => {});
    await page.evaluate(async id => {
        await window.mxMatrixClientPeg.get().joinRoom(id);
        location.hash = "/room/" + id;
    }, id);
    await page.getByRole("button", { name: "Video call", exact: true }).first().waitFor();
    process.stdout.write("ready\n");
}

// Standalone Element Call, with its own Matrix session and per-participant keys.
async function standalone(browser, password, port, room, read) {
    const page = await newPage(browser);
    const base = "http://localhost:" + port;
    await page.route(base + "/**", route => {
        const { pathname } = new URL(route.request().url());
        if (pathname === "/config.json") return route.fulfill({ json: {
            default_server_config: { "m.homeserver": { base_url: "http://localhost:18708", server_name: "localhost:8448" } },
            livekit: { livekit_service_url: "http://localhost:18709" },
            matrix_rtc_mode: "matrix_2_0"
        }});
        if (route.request().isNavigationRequest()) return route.continue({ url: base + "/index.html" });
        return route.continue();
    });
    page.on("response", r => {
        if (new URL(r.url()).pathname.endsWith("/sfu/get")) console.error("audio auth", r.status());
    });
    await page.goto(base + "/login");
    await page.getByTestId("login_username").fill("erin");
    await page.getByTestId("login_password").fill(password);
    await page.getByTestId("login_login").click();
    await page.waitForFunction(() => window.matrixclient?.getCrypto());
    const device = await page.evaluate(async password => {
        const client = window.matrixclient;
        await client.getCrypto().bootstrapCrossSigning({
            authUploadDeviceSigningKeys: async upload => {
                try { await upload({}); }
                catch (e) {
                    if (!e.data?.session) throw e;
                    await upload({ type: "m.login.password", identifier: { type: "m.id.user", user: "erin" },
                        password, session: e.data.session });
                }
            }
        });
        return client.getDeviceId();
    }, password);
    await page.waitForFunction(id => window.matrixclient.getRoom(id)?.getMyMembership() === "invite", room);
    await page.evaluate(async id => { await window.matrixclient.joinRoom(id); }, room);
    await page.waitForFunction(id => window.matrixclient.getRoom(id)?.hasEncryptionStateEvent(), room);
    process.stdout.write("ready\n" + device + "\n");
    for (const first of [false, true]) {
        assert.equal(await read(), true);
        await page.goto(base + "/room?roomId=" + encodeURIComponent(room) + (first ? "&sendNotificationType=ring" : ""));
        await page.getByTestId("lobby_joinCall").click();
        await page.getByTestId("incall_leave").waitFor();
        if (first) process.stdout.write("dial\n");
        for (;;) {
            const command = await read();
            if (command === "leave") {
                await page.getByTestId("incall_leave").click();
                await page.getByTestId("incall_leave").waitFor({ state: "hidden" });
                process.stdout.write("leave\n");
                break;
            }
            if (command === "silence") {
                await page.getByTestId("incall_mute").click();
                process.stdout.write("silent\n");
                continue;
            }
            assert.equal(command, "sample");
            process.stdout.write(await page.evaluate(sampleAudio) + "\n");
        }
    }
}

async function main() {
    const modern = process.argv[2] === "standalone";
    const lines = createInterface({ input: process.stdin })[Symbol.asyncIterator]();
    const read = async () => JSON.parse((await lines.next()).value);
    const browser = await launch(modern ? process.env.ELEMENT_TONE : undefined);
    const server = spawn("python3", [
        "-u", "-m", "http.server", "0", "--bind", "127.0.0.1", "--directory", modern ? process.env.ELEMENT_CALL_DIR : process.env.ELEMENT_WEB_DIR
    ], { stdio: ["ignore", "pipe", "ignore"] });
    try {
        const [room, password] = await read();
        const output = createInterface({ input: server.stdout })[Symbol.asyncIterator]();
        const port = (await output.next()).value?.match(/port (\d+)/)?.[1];
        assert.ok(port, "Element Web server did not start");
        if (modern) return await standalone(browser, password, port, room, read);
        const page = await element(browser, password, port);
        const video = page.getByRole("button", { name: "Video call", exact: true }).first();
        const join = page.getByRole("button", { name: /^Join/ }).first();
        await enter(page, room);
        if (process.argv[2] === "native") {
            const device = await page.evaluate(() => window.mxMatrixClientPeg.get().getDeviceId());
            process.stdout.write(device + "\n");
            assert.equal(await read(), true);
            await join.click();
            const measure = async () => {
                const peer = await elementCall(page, 1);
                for (;;) {
                    const command = await read();
                    if (command === "leave") return await leave(peer);
                    if (command === "silence") {
                        await peer.frame.evaluate(() => {
                            for (const { oscillator } of window.sources) oscillator.stop();
                        });
                        process.stdout.write("silent\n");
                        continue;
                    }
                    assert.equal(command, "sample");
                    const hits = await peer.frame.evaluate(sampleAudio);
                    process.stdout.write(hits + "\n");
                }
            };
            await measure();
            await video.click();
            await page.getByText("Element Call", { exact: true }).first().click({ timeout: 1200 }).catch(() => {});
            process.stdout.write("dial\n");
            return await measure();
        }
        const outgoing = await open(browser, await read(), 0, syntheticScreen);
        await join.click();
        const first = await elementCall(page, 1);
        await verify("outgoing", [outgoing, first]);
        await share(outgoing, first);
        await share(first, outgoing);
        await stopVideo(outgoing, first);
        assert.equal(await read(), true);
        await leave(first);

        await video.click();
        await page.getByText("Element Call", { exact: true }).first().click({ timeout: 1200 }).catch(() => {});
        const caller = await elementCall(page, 1);
        process.stdout.write("dial\n");
        const incoming = await open(browser, await read(), 0);
        await verify("incoming", [incoming, caller]);
        await leave(caller);

        await enter(page, await read());
        const group = await Promise.all((await read()).map((url, i) => open(browser, url, i)));
        await join.click();
        await verify("group", [...group, await elementCall(page, 2)]);
    } finally {
        server.kill();
        await browser.close();
        process.stdin.destroy();
    }
}
main().catch(error => { console.error(error.name, error.stack?.match(/matrixrtc-\w+.cjs:\d+/)?.[0]); process.exitCode = 1; });

async function elementCall(page, index) {
    await page.locator("iframe").first().waitFor();
    const frame = page.frames().at(-1);
    await frame.getByText("Join call", { exact: true }).first().click({ timeout: 4000 }).catch(() => {});
    let missing = 0;
    page.on("console", message => { if (message.text().includes("MissingKey")) missing++; });
    return reader(page, frame, index, () => missing);
}

// Start the measurement only once every expected video track is decoding.
async function ready(read, videos) {
    for (let i = 0; i < 15; i++) {
        await wait(1000);
        const row = await read();
        const tracks = Object.values(row.tracks);
        if (tracks.filter(([type, n]) => type === "video" && n > 0).length === videos) return row;
    }
    assert.fail("Timed out waiting for remote media");
}

async function verify(scenario, clients) {
    await Promise.all(clients.map(read => ready(read, clients.length - 1)));
    const sample = () => Promise.all(clients.map(read => read()));
    const before = await sample();
    await wait(4000);
    const after = await sample();
    after.forEach((result, i) => {
        const deltas = assertMedia(before[i], result, clients.length - 1);
        console.error(scenario, "receiver", i, JSON.stringify(deltas));
    });
}

// Keep the camera track and call alive, but detach the source from the sender.
async function stopVideo(sender, receiver) {
    await sender.frame.evaluate(async () => {
        const video = pc.flatMap(c => c.getSenders()).filter(s => s.track?.kind === "video" && s.track.readyState === "live");
        if (video.length !== 1) throw new Error("Expected one live camera");
        await video[0].replaceTrack(null);
    });
    await wait(1800);
    const before = await receiver();
    await wait(3000);
    const after = await receiver();
    assertMedia(before, after, 1, 0);
    assert.throws(() => assertMedia(before, after, 1), assert.AssertionError);
    console.error("stopped receiver 1 video 0");
    process.stdout.write("stopped\n");
}

async function leave(peer) {
    await peer.frame.getByTestId("incall_leave").click();
    process.stdout.write("leave\n");
    await wait(5000);
    assert.ok(peer.frame.isDetached());
}

function syntheticScreen() {
    if (!navigator.mediaDevices) return;
    navigator.mediaDevices.getDisplayMedia = async function syntheticDisplay() {
        const canvas = document.createElement("canvas");
        canvas.width = 640;
        canvas.height = 360;
        const stream = canvas.captureStream(12);
        window.screenTrack = stream.getVideoTracks()[0];
        const ctx = canvas.getContext("2d");
        const timer = setInterval(() => {
            if (screenTrack.readyState === "ended") clearInterval(timer);
            ctx.fillStyle = "hsl(" + Date.now() % 360 + " 100% 50%)";
            ctx.fillRect(0, 0, canvas.width, canvas.height);
        }, 75);
        return stream;
    };
}

async function share(sender, receiver) {
    assert.ok(await sender.frame.evaluate(() => navigator.mediaDevices.getDisplayMedia.name === "syntheticDisplay"));
    const toggle = sender.frame.getByTestId("incall_screenshare");
    await toggle.click();
    const before = await ready(receiver, 2);
    await wait(3000);
    assertMedia(before, await receiver(), 1, 2);
    await toggle.click();
    await sender.frame.waitForFunction(() => window.screenTrack?.readyState === "ended");
    await wait(1800);
    const stopped = await receiver();
    await wait(2500);
    assertMedia(stopped, await receiver(), 1);
}

// Change only Chromium's simulated input. Element still handles signalling and keys.
function syntheticAudio() {
    if (!navigator.mediaDevices) return;
    const get = navigator.mediaDevices.getUserMedia.bind(navigator.mediaDevices);
    navigator.mediaDevices.getUserMedia = async options => {
        const stream = await get(options);
        for (const track of stream.getAudioTracks()) {
            const context = new AudioContext();
            const oscillator = context.createOscillator();
            oscillator.frequency.value = 700;
            const output = context.createMediaStreamDestination();
            oscillator.connect(output);
            oscillator.start();
            await context.resume();
            stream.removeTrack(track);
            track.stop();
            stream.addTrack(output.stream.getAudioTracks()[0]);
            (window.sources ??= []).push({ context, oscillator, output });
        }
        return stream;
    };
}

async function sampleAudio() {
    const tracks = [];
    const snapshots = new Map();
    let inbound;
    for (let i = 0; i < 20 && !tracks.length; i++) {
        for (const connection of pc) {
            if (connection.connectionState !== "connected") continue;
            // A full reconnect can leave a live receiver with frozen counters.
            const previous = snapshots.get(connection);
            const stats = await connection.getStats();
            snapshots.set(connection, stats);
            for (const stat of stats.values()) {
                if (stat.type !== "inbound-rtp" || stat.kind !== "audio" ||
                    !(stat.bytesReceived > previous?.get(stat.id)?.bytesReceived)) continue;
                const receiver = connection.getReceivers().find(r => r.track?.id === stat.trackIdentifier);
                if (receiver?.track.readyState === "live") {
                    tracks.push(receiver.track);
                    inbound = { connection, stat };
                }
            }
        }
        if (!tracks.length) await new Promise(resolve => setTimeout(resolve, 300));
    }
    if (tracks.length !== 1) return -1 - tracks.length;
    const ctx = new AudioContext();
    try {
        const analyser = ctx.createAnalyser();
        analyser.smoothingTimeConstant = 0;
        ctx.createMediaStreamSource(new MediaStream(tracks)).connect(analyser);
        await ctx.resume();
        const spectrum = new Float32Array(analyser.frequencyBinCount);
        let hits = 0;
        for (let n = 0; n < 20; n++) {
            await new Promise(resolve => setTimeout(resolve, 50));
            analyser.getFloatFrequencyData(spectrum);
            const peak = Math.max(...spectrum);
            const hz = spectrum.indexOf(peak) * ctx.sampleRate / analyser.fftSize;
            if (peak > -55 && Math.abs(hz - 1100) < 40) hits++;
        }
        const current = (await inbound.connection.getStats()).get(inbound.stat.id);
        if (hits && !(current?.totalSamplesReceived > inbound.stat.totalSamplesReceived &&
                      current.totalAudioEnergy > inbound.stat.totalAudioEnergy)) return -2;
        return hits;
    } finally {
        await ctx.close();
    }
}
