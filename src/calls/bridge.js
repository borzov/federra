"use strict";
const ticket = location.hash.slice(1);
history.replaceState(null, "", "/");
const channel = new WebSocket("ws://" + location.host + "/call", ticket);
const frame = document.createElement("iframe");
const statusText = document.querySelector("p");
const title = document.title;
let origin, widgetId, ended;
window.addEventListener("focus", () => { if (frame.isConnected) document.title = title; });
function closeCall() {
    frame.remove();
    channel.close();
    statusText.textContent = document.title = ended || title;
}
window.addEventListener("pagehide", closeCall);
channel.onclose = closeCall;
channel.onerror = closeCall;
channel.onmessage = event => {
    const packet = JSON.parse(event.data);
    if (!origin) {
        const url = new URL(packet.url);
        origin = url.origin;
        widgetId = packet.id;
        ended = packet.ended;
        if (!window.isSecureContext || !window.RTCPeerConnection ||
            !(window.RTCRtpScriptTransform || RTCRtpSender.prototype.createEncodedStreams)) {
            ended = packet.unsupported;
            closeCall();
            return;
        }
        frame.title = "Element Call";
        frame.sandbox = "allow-scripts allow-same-origin";
        frame.allow = "microphone; camera; display-capture; autoplay; fullscreen; speaker-selection";
        frame.referrerPolicy = "no-referrer";
        frame.src = url.href;
        document.body.append(frame);
    } else if (packet.focus === true) {
        document.title = "▶ " + title;
        window.focus();
        frame.focus();
    } else if (packet.widgetId === widgetId) {
        frame.contentWindow.postMessage(packet, origin);
    }
};
window.addEventListener("message", event => {
    if (!origin || event.source !== frame.contentWindow || event.origin !== origin ||
        event.data?.widgetId !== widgetId || channel.readyState !== WebSocket.OPEN) return;
    channel.send(JSON.stringify(event.data));
});
