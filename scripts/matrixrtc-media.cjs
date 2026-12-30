// Only synthetic devices and fresh browser contexts. Never print launch URLs or event contents.
const assert = require("node:assert/strict");
const wait = ms => new Promise(resolve => setTimeout(resolve, ms));

async function newPage(browser, init) {
    const context = await browser.newContext({ locale: "en-US", permissions: ["camera", "microphone"] });
    await context.route("**/*", route => {
        const dest = new URL(route.request().url());
        if (!["localhost", "127.0.0.1"].includes(dest.hostname)) return route.abort();
        if (dest.pathname === "/.well-known/matrix/client") {
            return route.fulfill({ headers: { "Access-Control-Allow-Origin": "*" }, json: {
                "m.homeserver": { base_url: "http://localhost:18708" },
                "org.matrix.msc4143.rtc_foci": [{ type: "livekit", livekit_service_url: "http://localhost:18709" }]
            }});
        }
        return route.continue();
    });
    const page = await context.newPage();
    if (init) await page.addInitScript(init);
    await page.addInitScript(() => {
        window.pc = [];
        const original = window.RTCPeerConnection;
        window.RTCPeerConnection = class extends original {
            constructor(...args) { super(...args); window.pc.push(this); }
        };
        window.indices = new Set();
        addEventListener("message", ({ data }) => {
            if (data?.api !== "fromWidget" || data.action !== "send_to_device") return;
            for (const devices of Object.values(data.data.messages)) {
                for (const content of Object.values(devices)) {
                    const key = content.media_key ?? content.keys;
                    if (key) indices.add(key.index);
                }
            }
        });
    });
    return page;
}

async function open(browser, url, index, init) {
    const page = await newPage(browser, init);
    let missing = 0;
    page.on("console", message => { if (message.text().includes("MissingKey")) missing++; });
    await page.goto(url, {waitUntil: "domcontentloaded"});
    await page.locator("iframe").waitFor();
    const frame = page.frames()[1];
    await wait(4500 + 1700 * index);
    await frame.getByText(/Join call|Start call|Присоединиться|Начать звонок/i).first().click({ timeout: 15000 });
    return reader(page, frame, index, () => missing);
}

function reader(page, frame, index, errors) {
    const read = async () => {
        if (frame.isDetached()) return null;
        const tracks = await frame.evaluate(async () => {
            const result = {};
            for (const pc of window.pc) {
                for (const stat of (await pc.getStats()).values()) {
                    if (stat.type === "inbound-rtp") {
                        result[stat.id] = [stat.kind, stat.framesDecoded ?? stat.totalSamplesReceived, stat.totalAudioEnergy];
                    }
                }
            }
            return result;
        });
        const keys = await page.evaluate(() => indices.size);
        console.error(index, "MissingKey", errors(), "indices", keys, Object.values(tracks));
        return { tracks, keys };
    };
    return Object.assign(read, { frame });
}

async function main() {
    const urls = JSON.parse(require("node:fs").readFileSync(0, "utf8"));
    const browser = await launch();
    try {
        console.error(browser.version());
        await wait(4000);
        const clients = await Promise.all(urls.map((url, i) => open(browser, url, i)));
        const sample = () => Promise.all(clients.map(read => read()));
        if (process.argv[2] === "unsigned") {
            await wait(5000);
            assert.ok((await sample()).every(row => !row));
            return;
        }
        let initial;
        for (let n = 0; n < 10; n++) {
            await wait(4000);
            initial = await sample();
            if (initial.every(row => row && Object.keys(row.tracks).length === 4)) break;
        }
        for (const count of [2, 1]) {
            const before = count === 2 ? initial : await sample();
            await wait(3500);
            const after = await sample();
            if (count === 1) assert.equal(after[2], null);
            for (let i = 0; i <= count; i++) {
                assertMedia(before[i], after[i], count);
                if (count === 1) assert.ok(after[i].keys > initial[i].keys);
            }
            if (count === 2) {
                process.stdout.write("leave\n");
                await wait(12000);
            }
        }
    } finally {
        await browser.close();
    }
}
if (require.main === module) main().catch(error => { console.error(error.name, error.stack?.match(/matrixrtc-media.cjs:\d+/)?.[0]); process.exitCode = 1; });

function launch(tone) {
    const { chromium } = require("playwright-core");
    return chromium.launch({ executablePath: process.env.CHROME_BIN || "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome", args: [
        ...(tone ? ["--use-file-for-fake-audio-capture=" + tone] : []),
        "--allow-loopback-in-peer-connection", "--use-fake-device-for-media-stream",
        "--use-fake-ui-for-media-stream", "--disable-background-timer-throttling"
    ]});
}

function mediaDeltas(before, after) {
    const deltas = { audio: [], video: [] };
    for (const [id, [kind, count, energy]] of Object.entries(after.tracks)) {
        const previous = before.tracks[id];
        if (kind !== previous?.[0] || !(count > previous[1])) continue;
        if (kind === "audio" && !(energy > previous[2])) continue;
        deltas[kind].push(count - previous[1]);
    }
    return deltas;
}

function assertMedia(before, after, count, videos = count) {
    const deltas = mediaDeltas(before, after);
    assert.equal(deltas.audio.length, count);
    assert.equal(deltas.video.length, videos);
    return deltas;
}

module.exports = { assertMedia, mediaDeltas, newPage, open, reader, launch, wait };
