// Exercise a real Element Web bundle in an isolated browser. Never log URLs, credentials or payloads.
const assert = require("node:assert/strict");
const { spawn } = require("node:child_process");
const { createInterface } = require("node:readline");
const { assertMedia, newPage, open, reader, launch, wait } = require("./matrixrtc-media.cjs");

async function element(browser, password, port) {
    const page = await newPage(browser, syntheticScreen);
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

async function main() {
    const lines = createInterface({ input: process.stdin })[Symbol.asyncIterator]();
    const read = async () => JSON.parse((await lines.next()).value);
    const browser = await launch();
    const server = spawn("python3", [
        "-u", "-m", "http.server", "0", "--bind", "127.0.0.1", "--directory", process.env.ELEMENT_WEB_DIR
    ], { stdio: ["ignore", "pipe", "ignore"] });
    try {
        const [room, password] = await read();
        const output = createInterface({ input: server.stdout })[Symbol.asyncIterator]();
        const port = (await output.next()).value?.match(/port (\d+)/)?.[1];
        assert.ok(port, "Element Web server did not start");
        const page = await element(browser, password, port);
        const video = page.getByRole("button", { name: "Video call", exact: true }).first();
        const join = page.getByRole("button", { name: /^Join/ }).first();
        await enter(page, room);
        const outgoing = await open(browser, await read(), 0, syntheticScreen);
        await join.click();
        const first = await elementCall(page, 1);
        await verify([outgoing, first]);
        await share(outgoing, first);
        await share(first, outgoing);
        await leave(first);

        await video.click();
        await page.getByText("Element Call", { exact: true }).first().click({ timeout: 1200 }).catch(() => {});
        const caller = await elementCall(page, 1);
        process.stdout.write("dial\n");
        const incoming = await open(browser, await read(), 0);
        await verify([incoming, caller]);
        await leave(caller);

        await enter(page, await read());
        const group = await Promise.all((await read()).map((url, i) => open(browser, url, i)));
        await join.click();
        await verify([...group, await elementCall(page, 2)]);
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

async function verify(clients) {
    await Promise.all(clients.map(read => ready(read, clients.length - 1)));
    const sample = () => Promise.all(clients.map(read => read()));
    const before = await sample();
    await wait(4000);
    const after = await sample();
    after.forEach((result, i) => assertMedia(before[i], result, clients.length - 1));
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
