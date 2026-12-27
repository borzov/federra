"use strict";
const ticket = location.hash.slice(1);
history.replaceState(null, "", "/");
const channel = new WebSocket("ws://" + location.host + "/call", ticket);
const frame = document.createElement("iframe");
const statusText = document.querySelector("p");
let origin, widgetId;
function closeCall() {
    frame.remove();
    channel.close();
    statusText.textContent = document.title;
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
        document.title = packet.ended;
        if (!window.isSecureContext || !window.RTCPeerConnection ||
            !(window.RTCRtpScriptTransform || RTCRtpSender.prototype.createEncodedStreams)) {
            document.title = packet.unsupported;
            closeCall();
            return;
        }
        frame.title = "Element Call";
        frame.sandbox = "allow-scripts allow-same-origin";
        frame.allow = "microphone; camera; display-capture; autoplay; fullscreen; speaker-selection";
        frame.referrerPolicy = "no-referrer";
        frame.src = url.href;
        document.body.append(frame);
    } else if (packet.widgetId === widgetId) {
        frame.contentWindow.postMessage(packet, origin);
    }
};
window.addEventListener("message", event => {
    if (!origin || event.source !== frame.contentWindow || event.origin !== origin ||
        event.data?.widgetId !== widgetId || channel.readyState !== WebSocket.OPEN) return;
    channel.send(JSON.stringify(event.data));
});
