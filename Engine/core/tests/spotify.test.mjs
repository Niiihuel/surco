// The script of Spotify's songs, with made-up audio, licences and modules: what a browser with a network does not do on demand.
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import test from "node:test";
import { Script } from "node:vm";

const script = new Script(readFileSync(new URL("../src/spotify.js", import.meta.url), "utf8"));

const box = (name, ...parts) => {
  const body = Buffer.concat(parts), head = Buffer.alloc(8);
  head.writeUInt32BE(8 + body.length);
  head.write(name, 4, "latin1");
  return Buffer.concat([head, body]);
};
const numbers = (...list) => { const all = Buffer.alloc(4 * list.length); list.forEach((n, i) => all.writeUInt32BE(n, 4 * i)); return all; };
// A header and two pieces of ten seconds and five, with 100 bytes and 50.
const header = Buffer.concat([box("ftyp", numbers(1)), box("moov", Buffer.alloc(40))]);
const index = box("sidx", numbers(0, 1, 1000, 0, 0, 2, 100, 10_000, 0, 50, 5_000, 0));
const audio = Buffer.concat([header, index, box("moof", Buffer.alloc(142))]);
const first = header.length + index.length;

function page({ widevine = true, phone = false, answers = {} } = {}) {
  const events = [], asked = [], media = [], ticks = [];
  class Audio extends EventTarget {
    paused = true;
    duration = 15;
    currentTime = 0;
    buffered = { length: 0 };
    constructor() { super(); media.push(this); }
    play() { this.paused = false; return Promise.resolve(); }
    pause() { this.paused = true; }
    load() {}
    removeAttribute() { this.src = ""; }
    async setMediaKeys(keys) { this.mediaKeys = keys; }
    webkitSetMediaKeys() {
      this.webkitKeys = { createSession: (type, data) => (this.session = Object.assign(new EventTarget(), { data, update: (key) => { this.key = key; } })) };
    }
  }
  class MediaSource extends EventTarget {
    constructor() { super(); queueMicrotask(() => this.dispatchEvent(new Event("sourceopen"))); }
    addSourceBuffer() { return Object.assign(new EventTarget(), { appendBuffer() { queueMicrotask(() => this.dispatchEvent(new Event("updateend"))); } }); }
  }
  const session = () => Object.assign(new EventTarget(), { keyStatuses: new Map(), generateRequest: async () => {}, update: async () => {}, close: async () => {} });
  const window = {
    location: { host: "open.spotify.com" }, Audio, MediaSource, Uint8Array, DataView, btoa, queueMicrotask,
    URL: { createObjectURL: () => "blob:", revokeObjectURL() {} },
    navigator: widevine ? { requestMediaKeySystemAccess: async () => ({ createMediaKeys: async () => ({ createSession: () => (window.session = session()) }) }) } : {},
    // The waits are over at once.
    setTimeout: (done) => setImmediate(done), setInterval(tick) { ticks.push(tick); return tick; }, clearInterval() {},
    surcoTell(text) { events.push(JSON.parse(text)); },
    async fetch(url, { headers = {}, method = "GET" } = {}) {
      asked.push({ url, method, ...headers });
      const status = answers[url]?.shift();
      if (status) return { status, ok: false };
      const [from, to] = (headers.Range?.slice(6) ?? "0-").split("-").map(Number);
      const data = method === "POST" ? Buffer.from("key") : url === "certificate" ? Buffer.from("cert") : audio.subarray(from, to + 1);
      return { status: headers.Range ? 206 : 200, ok: true, arrayBuffer: async () => new Uint8Array(data).buffer };
    },
  };
  if (phone) window.WebKitMediaKeys = class {};
  window.top = window.window = window;
  script.runInNewContext(window);
  const settle = async () => { for (let i = 0; i < 60; i++) await new Promise((done) => setImmediate(done)); };
  const source = (more) => window.surco.source({ id: "a", url: "audio", license: "licence", headers: { token: "1" }, file: "f1", certificate: "certificate", ...more });
  return { window, events, asked, media, ticks, settle, source, names: () => events.map(({ name }) => name) };
}

test("without the module the user is told what to do, in words", async () => {
  const { window, events, settle, source } = page({ widevine: false });
  window.surco.load({ id: "a", load: 1, play: true });
  source();
  await settle();
  assert.deepEqual(events[0], { load: 1, name: "source", value: "a" });
  assert.match(events[1].value, /^This browser has no Widevine/);
  assert.equal(events.length, 2);
});

test("the index says which bytes are asked for", async () => {
  const { window, asked, settle, source, names } = page();
  window.surco.load({ id: "a", load: 1, play: false });
  source();
  await settle();
  assert.deepEqual(asked.map(({ Range }) => Range).slice(0, 2), ["bytes=0-65535", `bytes=${first}-${first + 99}`]);
  assert.deepEqual(names(), ["source"]);
});

test("an address that is over is asked for again, and only then", async () => {
  const { window, asked, events, settle, source } = page({ answers: { audio: [500, 403] } });
  window.surco.load({ id: "a", load: 1 });
  source();
  await settle();
  // The first answer was the network's, the second one the address's.
  assert.equal(events.filter(({ name }) => name === "source").length, 2);
  source({ url: "fresh" });
  await settle();
  assert.deepEqual(asked.slice(0, 4).map(({ url }) => url), ["audio", "audio", "fresh", "fresh"]);
});

test("a song says its format, and one that comes back as another file is loaded again", async () => {
  const { window, events, media, settle, source, names } = page({ answers: { audio: [500, 403] } });
  window.surco.load({ id: "a", load: 1 });
  source({ format: "AAC_256" });
  media[0].dispatchEvent(new Event("canplay"));
  assert.deepEqual(events.slice(1).map(({ name, value }) => [name, value]), [["format", "AAC_256"], ["ready", 15000]]);
  await settle();
  source({ file: "f2", format: "AAC_128" });
  assert.equal(names().at(-1), "failed");
});

test("a licence renews its token once, and a refusal is told in words", async () => {
  const { window, asked, events, media, settle, source } = page({ answers: { licence: [401, 403] } });
  window.surco.load({ id: "a", load: 1 });
  source();
  await settle();
  media[0].dispatchEvent(Object.assign(new Event("encrypted"), { initDataType: "cenc", initData: new ArrayBuffer(1) }));
  await settle();
  window.session.dispatchEvent(Object.assign(new Event("message"), { message: new ArrayBuffer(1) }));
  await settle();
  source({ headers: { token: "2" } });
  await settle();
  assert.deepEqual(asked.filter(({ method }) => method === "POST").map(({ token }) => token), ["1", "2"]);
  assert.deepEqual(events.at(-1), { load: 1, name: "failed", value: "Spotify does not let this account play it" });
});

test("a song that waits its turn fails in silence and does not stop what plays", async () => {
  const { window, media, settle, source, names } = page();
  window.surco.load({ id: "a", load: 1 });
  source();
  await settle();
  window.surco.preload({ id: "b" });
  window.surco.source({ id: "b", error: "No." });
  await settle();
  assert.deepEqual(names(), ["source", "source"]);
  media[0].dispatchEvent(new Event("ended"));
  assert.equal(names().at(-1), "ended");
});

test("an iPhone gets the song as a list with Apple's lock, and its key", async () => {
  const { window, media, settle, source, names } = page({ phone: true });
  window.surco.load({ id: "a", load: 1 });
  source();
  await settle();
  const list = Buffer.from(media[0].src.split(",")[1], "base64").toString().split("\n");
  assert.ok(list.includes("#EXT-X-TARGETDURATION:10") && list.includes(`#EXT-X-MAP:URI="audio",BYTERANGE="${first}@0"`));
  assert.deepEqual(list.filter((row) => row.startsWith("#EXT-X-BYTERANGE")), [`#EXT-X-BYTERANGE:100@${first}`, `#EXT-X-BYTERANGE:50@${first + 100}`]);
  assert.ok(list.some((row) => row.includes('URI="skd://f1"')));
  media[0].dispatchEvent(Object.assign(new Event("webkitneedkey"), { initData: new Uint8Array([7]) }));
  // What the audio said, and then the name of the key and the certificate, each after its length.
  assert.deepEqual([...media[0].session.data], [7, 4, 0, 0, 0, 102, 0, 49, 0, 4, 0, 0, 0, ...Buffer.from("cert")]);
  media[0].session.dispatchEvent(Object.assign(new Event("webkitkeymessage"), { message: new Uint8Array(1) }));
  await settle();
  assert.equal(Buffer.from(media[0].key).toString(), "key");
  assert.ok(!names().includes("failed"));
});
