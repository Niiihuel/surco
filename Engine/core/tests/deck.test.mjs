// Exercise the same script as Chromium and the phone web views, with a clock we can advance without a network.
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import test from "node:test";
import { Script } from "node:vm";

const script = new Script(readFileSync(new URL("../src/deck.js", import.meta.url), "utf8"));

function page({ early = false, limited = false, host = "www.deezer.com", mediaSession, managed = false, platform } = {}) {
  const events = [], loads = [], stops = [];
  let tick;
  class Media {
    muted = false;
    paused = true;
    get src() { return this.url; }
    set src(url) { this.url = url; }
    closest() { return this.jingle; }
    play() { this.mutedAtPlay = this.muted; this.paused = false; return Promise.resolve(); }
    pause() { this.paused = true; }
  }
  const player = {
    playerLoaded: true, user_status: { limited }, type: "mod", index: 0, position: 0,
    getPlayerType() { return this.type; },
    isAdvertisingAllowed: () => true,
    isLimited() { return this.user_status.limited; },
    getNbSongs: () => 1,
    getSongId() { return this.id; },
    getCurrentSong() { return this.original; },
    getIndexSong() { return this.index; },
    getPosition() { return this.position; },
    getDuration: () => 180,
    isLoading: () => false,
    isPlaying() { return this.playing; },
    loadTracks({ id, autoplay, addQueue }) {
      loads.push(id);
      if (!addQueue) Object.assign(this, { id, playing: autoplay, position: 0, index: 0 });
    },
    stopAudioAds(normal) {
      stops.push(normal);
      if (!this.wait) this.type = "mod";
    },
    control: {
      pause() { player.playing = false; },
      play() { player.playing = true; },
      seek(fraction) { player.position = fraction * (limited ? 30 : 180); },
      setVolume(level) { player.volume = level; },
      getAudioQuality: () => player.quality,
      setAudioQuality(quality) { player.quality = quality; },
    },
  };
  const document = new EventTarget();
  document.querySelectorAll = () => [];
  const window = {
    location: { host }, HTMLMediaElement: Media, document, navigator: { mediaSession, platform },
    addEventListener(name, fn) { this[name] = fn; },
    setInterval(fn) { tick = fn; }, clearInterval() {}, queueMicrotask,
    surcoTell(text) { events.push(JSON.parse(text)); },
  };
  if (managed) window.ManagedMediaSource = class {};
  window.top = window.window = window;
  if (!early) window.dzPlayer = player;
  script.runInNewContext(window);
  if (early) window.dzPlayer = player;
  tick?.();
  const step = (n = 1) => { while (n--) tick(); };
  function start() {
    window.surco.load({ id: "a", load: 1, position: 0, play: true });
    step(2);
  }
  return { window, deck: window.surco, player, events, loads, stops, step, start, Media };
}

test("each song is asked for in the quality that was chosen by then, and says the one that came", () => {
  const { player, deck, events, step } = page();
  const formats = () => events.filter(({ name }) => name === "format").map(({ value }) => value);
  deck.load({ id: "a", load: 1, position: 0, play: true, quality: "lossless" });
  assert.equal(player.quality, "lossless");
  step(2);
  assert.deepEqual(formats(), []);
  // The account or the song had less.
  player.logTrack = { media: { format: "MP3_320" } };
  step(3);
  assert.deepEqual(formats(), ["MP3_320"]);
  deck.preload({ id: "b", quality: "standard" });
  assert.equal(player.quality, "standard");
  Object.assign(player, { id: "b", index: 1, logTrack: { media: {} } });
  step(2);
  assert.deepEqual(formats(), ["MP3_320"]);
  player.logTrack.media.format = "MP3_128";
  step(2);
  assert.deepEqual(formats(), ["MP3_320", "MP3_128"]);
});

test("the ad check is off before the site first uses the player and on late injection", () => {
  for (const early of [true, false]) {
    const { player, events, start, window } = page({ early, limited: true });
    assert.equal(player.isAdvertisingAllowed(), false);
    const play = window.HTMLMediaElement.prototype.play;
    script.runInNewContext(window);
    assert.equal(window.HTMLMediaElement.prototype.play, play);
    start();
    assert.deepEqual(events[1], { load: 1, name: "ready", value: 30000 });
    assert.equal(player.isLimited(), true);
  }
  const other = page({ host: "other.example" });
  assert.equal(other.player.isAdvertisingAllowed(), true);
  assert.equal(other.deck, undefined);
});

test("a break in a song stays silent, ends once and returns to the same position and volume", async () => {
  const { deck, events, player, loads, stops, start, step, Media, window } = page();
  deck.volume({ volume: 0.35 });
  start();
  player.position = 42;
  step();
  events.length = 0;
  const ad = new Media();
  await ad.play();
  Object.assign(player, { type: "ads", position: 0, playing: false });
  window.sasVideoStart();
  await Promise.resolve();
  assert.equal(ad.muted && ad.paused, true);
  step(10);
  assert.deepEqual(stops, [true]);
  assert.deepEqual(loads, ["a"]);
  assert.deepEqual(events.map(e => e.name), ["buffering", "ready"]);
  assert.equal(player.position, 42);
  assert.equal(player.volume, 0.35);
  await ad.play();
  assert.equal(ad.mutedAtPlay, false);
});

test("a late jingle is muted before its first sound, even before the player type changes", async () => {
  const { Media, player, start, step, stops } = page();
  start();
  const ad = new Media();
  ad.jingle = true;
  await ad.play();
  assert.equal(ad.mutedAtPlay, true);
  player.type = "jingle";
  step(3);
  assert.deepEqual(stops, [true]);
  const music = new Media();
  await music.play();
  assert.equal(music.mutedAtPlay, false);
});

test("a break between songs advances exactly once to the preloaded regional substitute", () => {
  const { deck, events, player, loads, stops, start, step } = page();
  start();
  player.position = 175;
  step();
  deck.preload({ id: "b" });
  Object.assign(player, { type: "triton_ads", index: 1 });
  events.length = 0;
  step();
  // The queue moves before the new track's metadata and duration arrive.
  player.position = 0;
  step(4);
  assert.equal(player.position, 0);
  assert.deepEqual(events.map(e => e.name), ["buffering"]);
  Object.assign(player, { id: "local", original: "b" });
  player.isLoading = () => true;
  step(3);
  assert.equal(player.volume, 0);
  assert.deepEqual(events.map(e => e.name), ["buffering"]);
  player.isLoading = () => false;
  player.getDuration = () => 210;
  step(4);
  assert.deepEqual(stops, [false]);
  assert.deepEqual(loads, ["a", "b"]);
  assert.deepEqual(events.filter(e => e.name === "advanced"), [{ load: 1, name: "advanced", value: "b" }]);
  assert.deepEqual(events.filter(e => e.name === "ready"), [{ load: 1, name: "ready", value: 210000 }]);
  assert.equal(player.volume, 1);
});

test("a pause and seek in the gap keep the original song silent until the user resumes", async () => {
  const { deck, events, player, start, step, Media } = page();
  start();
  player.position = 14;
  step();
  Object.assign(player, { type: "ads", wait: true });
  const ad = new Media();
  ad.muted = true;
  await ad.play();
  step();
  deck.pause();
  deck.seek({ position: 52000 });
  Object.assign(player, { type: "mod", position: 0 });
  step(3);
  assert.equal(player.playing, false);
  assert.equal(ad.paused, true);
  deck.play();
  step(12);
  assert.equal(player.playing, true);
  assert.equal(Math.round(player.position * 1000), 52000);
  assert.deepEqual(events.filter(e => e.name === "position").map(e => e.value), [0, 14000, 52000]);
  await ad.play();
  assert.equal(ad.mutedAtPlay, true);
});

test("while the break closes only the latest selection, pause, seek and volume take effect", () => {
  const { deck, events, player, loads, stops, start, step } = page();
  start();
  Object.assign(player, { type: "ads", wait: true });
  step();
  deck.load({ id: "b", load: 2, position: 0, play: true });
  deck.load({ id: "c", load: 3, position: 0, play: true });
  deck.pause();
  deck.seek({ position: 27000 });
  deck.volume({ volume: 0.2 });
  step(20);
  assert.equal(player.volume, 0);
  assert.deepEqual(stops, [true]);
  assert.deepEqual(loads, ["a"]);
  assert.equal(events.some(e => e.load > 1), false);
  player.type = "mod";
  step(4);
  assert.deepEqual(loads, ["a", "c"]);
  assert.equal(player.playing, false);
  deck.play();
  step(10);
  assert.equal(player.position, 27);
  assert.equal(player.volume, 0.2);
  assert.equal(player.playing, true);
});

test("a television of 32 bits is a computer for Deezer, and an iPhone is still one", () => {
  assert.equal(page({ platform: "Linux armv7l" }).window.navigator.platform, "Linux x86_64");
  assert.equal(page({ platform: "iPhone" }).window.navigator.platform, "iPhone");
});

test("a missing stop method leaves a silent break out of song time and history", async () => {
  const { deck, player, events, step, loads, Media } = page();
  delete player.stopAudioAds;
  player.type = "triton_ads";
  const ad = new Media();
  await ad.play();
  assert.equal(ad.mutedAtPlay, true);
  deck.load({ id: "a", load: 1, position: 0, play: true });
  step(30);
  assert.deepEqual(events.map(e => e.name), ["open"]);
  assert.deepEqual(loads, []);
  player.type = "mod";
  step(3);
  assert.deepEqual(events.map(e => e.name), ["open", "ready", "playing", "position"]);
  assert.equal(player.volume, 1);
});

test("a stuck player requests one fresh page instead of sitting in silence indefinitely", () => {
  const { player, events, start, step } = page();
  start();
  player.stopAudioAds = () => { throw new Error("player changed"); };
  player.type = "ads";
  events.length = 0;
  step(310);
  assert.equal(player.volume, 0);
  assert.deepEqual(events, [{ load: 1, name: "buffering" }, { load: 1, name: "stalled" }]);
});

test("WebKit keeps the song on the lock screen and still accepts the next song", () => {
  class Session {
    get metadata() { return this.info; }
    set metadata(value) { this.info = value; }
    setPositionState(state) { this.position = state.position; }
    setActionHandler(action, handler) {
      if (action === "previoustrack") throw new Error("unsupported");
      this[action] = handler;
    }
  }
  const session = new Session();
  const { player, Media, window, events, start, step } = page({ early: true, managed: true, mediaSession: session });
  assert.equal(window.MediaSource, window.ManagedMediaSource);
  const audio = new Media();
  audio.src = "blob:music";
  assert.equal(audio.src, "blob:music");
  assert.equal(audio.disableRemotePlayback, true);
  start();
  session.metadata = { title: "First", artwork: [{ src: "https://images.example/cover/a4x4/500x500.jpg", sizes: "250x250" }] };
  session.setPositionState({ position: 17 });
  session.setActionHandler("pause", () => player.control.pause());
  session.setActionHandler("seekforward", () => {});
  player.type = "ads";
  session.metadata = { title: "Ad", artwork: [] };
  session.setPositionState({ position: 0 });
  session.setActionHandler("pause", null);
  session.setActionHandler("nexttrack", null);
  assert.equal(session.metadata.title, "First");
  assert.match(session.metadata.artwork[0].src, /\/a4x4\/1000x1000\.jpg$/);
  assert.equal(session.position, 17);
  assert.equal(typeof session.pause, "function");
  assert.equal(session.seekforward, undefined);
  session.nexttrack();
  assert.equal(events.at(-1).name, "next");
  step(2);
  session.metadata = { title: "Second", artwork: [] };
  session.setPositionState({ position: 3 });
  assert.equal(session.metadata.title, "Second");
  assert.equal(session.position, 3);
});
