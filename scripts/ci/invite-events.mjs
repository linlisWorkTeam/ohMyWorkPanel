import assert from "node:assert/strict";

// Use the next authorized event as a barrier on the same connection, so
// a negative assertion never depends on a race against a fixed sleep.
export function observeEvents(origin, token) {
  const url = new URL("/ws", origin);
  url.protocol = "ws:";
  url.searchParams.set("token", token);
  const socket = new WebSocket(url);
  const messages = [];
  const seen = new Set();
  socket.addEventListener("message", event => {
    const value = JSON.parse(event.data);
    messages.push(value);
    if (value.messageId) seen.add(value.messageId);
  });
  const until = (ready) => new Promise((resolve, reject) => {
    const done = error => {
      clearTimeout(timer);
      socket.removeEventListener("message", check);
      if (error) reject(error);
      else resolve();
    };
    const check = () => { if (ready()) done(); };
    const timer = setTimeout(() => done(new Error("Expected authorized WebSocket event")), 10000);
    socket.addEventListener("message", check);
    check();
  });
  return {
    ready: () => until(() => messages.some(event => event.kind === "presence_snapshot")),
    received: id => until(() => seen.has(id)),
    excluded: id => assert.ok(!seen.has(id), "BR-215: group event outside current membership"),
    close: () => socket.close(),
  };
}
