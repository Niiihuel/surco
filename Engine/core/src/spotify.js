"use strict";
// Plays Spotify's songs with the module that the browser has for locked audio. Runs only in the hidden page, which has
// nothing else. A phone may put it there more than once.
if (window === top && location.host === "open.spotify.com" && !window.surco) (() => {
  const TYPE = 'audio/mp4; codecs="mp4a.40.2"';
  // How many seconds are read ahead.
  const AHEAD = 30;
  const FAIRPLAY = "com.apple.fps.1_0";
  // The song that plays and the one that follows it. The engine knows what it asked for by its number.
  let current = null, next = null, load = 0, volume = 1;
  const tell = (name, value) => surcoTell(JSON.stringify({ load, name, value }));

  const widevine = navigator.requestMediaKeySystemAccess?.("com.widevine.alpha", [{
    initDataTypes: ["cenc"],
    audioCapabilities: [{ contentType: TYPE, robustness: "SW_SECURE_CRYPTO" }],
  }]);
  widevine?.catch(() => {});

  // What is thrown as a text is for the user. Anything else is only for the log.
  const NO_WIDEVINE = "This browser has no Widevine. Open Chromium once and let it install it, or use Chrome.";
  const REFUSED = "Spotify does not let this account play it";

  // Where the header ends, and the place and time of every piece. Null when `data` is too short for it.
  function layout(data) {
    const view = new DataView(data);
    let header = 0, pieces = null;
    for (let at = 0; at + 16 <= view.byteLength;) {
      const small = view.getUint32(at);
      const size = small === 1 ? Number(view.getBigUint64(at + 8)) : small;
      const name = String.fromCharCode(...new Uint8Array(data, at + 4, 4));
      const end = at + size;
      if (size < 8 || name === "moof" || name === "mdat") throw new Error("this audio has no index");
      if (end > view.byteLength) return null;
      if (name === "moov") header = end;
      if (name === "sidx") {
        const wide = view.getUint8(at + 8) > 0;
        const scale = view.getUint32(at + 16);
        const number = (from) => wide ? Number(view.getBigUint64(from)) : view.getUint32(from);
        const width = wide ? 8 : 4;
        let time = number(at + 20), from = end + number(at + 20 + width);
        const list = at + 20 + 2 * width;
        pieces = [];
        for (let i = 0; i < view.getUint16(list + 2); i++) {
          const bytes = view.getUint32(list + 4 + 12 * i), length = view.getUint32(list + 8 + 12 * i);
          if (bytes >>> 31) throw new Error("this audio's index is not known");
          pieces.push({ from, to: from + bytes - 1, start: time / scale, end: (time + length) / scale });
          from += bytes;
          time += length;
        }
      }
      if (header && pieces?.length) return { header, pieces };
      at = end;
    }
    return null;
  }

  // The pieces as the list that an iPhone opens by itself, whose key goes by the name of the file.
  function listed({ url, file }, pieces) {
    const longest = Math.ceil(Math.max(...pieces.map(({ start, end }) => end - start)));
    const rows = pieces.flatMap(({ from, to, start, end }) => [`#EXTINF:${(end - start).toFixed(6)},`, `#EXT-X-BYTERANGE:${to + 1 - from}@${from}`, url]);
    return ["#EXTM3U", "#EXT-X-VERSION:7", `#EXT-X-TARGETDURATION:${longest}`, "#EXT-X-MEDIA-SEQUENCE:0", "#EXT-X-PLAYLIST-TYPE:VOD",
      `#EXT-X-KEY:METHOD=SAMPLE-AES,URI="skd://${file}",KEYFORMAT="com.apple.streamingkeydelivery",KEYFORMATVERSIONS="1"`,
      `#EXT-X-MAP:URI="${url}",BYTERANGE="${pieces[0].from}@0"`, ...rows, "#EXT-X-ENDLIST", ""].join("\n");
  }

  // What Apple's module begins with: what the audio says, the name of its key and Spotify's certificate, with their lengths.
  function asked(said, name, certificate) {
    const bytes = new Uint8Array(said.length + 4 + 2 * name.length + 4 + certificate.length);
    const view = new DataView(bytes.buffer);
    bytes.set(said);
    let at = said.length;
    view.setUint32(at, 2 * name.length, true);
    at += 4;
    for (const letter of name) { view.setUint16(at, letter.charCodeAt(0), true); at += 2; }
    view.setUint32(at, certificate.length, true);
    bytes.set(certificate, at + 4);
    return bytes;
  }

  const event = (target, name) => new Promise((done) => target.addEventListener(name, done, { once: true }));

  class Song {
    constructor({ id, position = 0, play = false, about }) {
      this.id = id;
      this.about = about;
      this.ready = false;
      this.busy = false;
      this.taken = new Set();
      const audio = this.audio = new Audio();
      audio.volume = volume;
      audio.currentTime = position / 1000;
      const on = (name, then) => audio.addEventListener(name, () => { if (this.audio) then(); });
      on("waiting", () => { if (this.ready) this.say("buffering"); });
      on("canplay", () => { this.ready = true; this.tellReady(); });
      on("playing", () => this.say("playing"));
      on("pause", () => { if (!audio.ended) this.say("paused"); });
      on("timeupdate", () => this.fill());
      on("seeking", () => { this.taken.clear(); this.fill(); });
      on("ended", () => this.end());
      on("error", () => this.fail(audio.error));
      this.open().catch((error) => this.fail(error));
      // An address that comes in the same turn as this, and after it, would undo it.
      if (play) this.play();
    }

    // A song that waits its turn says nothing.
    say(name, value) { if (this === current) tell(name, value); }

    tellReady() {
      this.say("format", this.format);
      this.say("ready", Math.round(this.audio.duration * 1000));
    }

    fail(why) {
      if (!this.audio) return;
      this.say("failed", typeof why === "string" ? why : { error: String(why?.message || why) });
      this.close();
      if (this === next) next = null;
    }

    play() { this.audio?.play().catch((error) => { if (error.name !== "AbortError") this.fail(error); }); }

    // Where its audio is, which the engine finds out. An address only lasts some hours.
    find() {
      return this.source = new Promise((done, fail) => {
        this.found = ({ error, ...source }) => {
          if (error) return fail(error);
          // With another quality its places are others: the engine loads it again from where it was.
          if (this.file && this.file !== source.file) return this.fail(new Error("the file is another"));
          this.file = source.file;
          this.format = source.format;
          done(source);
        };
        tell("source", this.id);
      });
    }

    async bytes(from, to) {
      // What was read ahead still sounds while a network that failed comes back.
      for (let wait = 500; ; wait *= 2) {
        const { url } = await this.source;
        const answer = await fetch(url, { headers: { Range: `bytes=${from}-${to}` } }).catch((error) => error);
        if (answer.status === 206) return answer.arrayBuffer();
        if (!this.audio || wait > 8000) throw new Error(`the audio answered ${answer.status ?? answer}`);
        await new Promise((done) => setTimeout(done, wait));
        if (answer.status === 403 || answer.status === 410) this.find();
      }
    }

    async license(message) {
      let { license, headers } = await this.source;
      let answer = await fetch(license, { method: "POST", headers, body: message });
      if (answer.status === 401) {
        ({ license, headers } = await this.find());
        answer = await fetch(license, { method: "POST", headers, body: message });
      }
      if (answer.status === 403) throw REFUSED;
      if (!answer.ok) throw new Error(`the licence answered ${answer.status}`);
      return answer.arrayBuffer();
    }

    async unlock({ initDataType, initData }) {
      if (this.session || !this.audio) return;
      const session = this.session = this.audio.mediaKeys.createSession();
      session.addEventListener("message", async ({ message }) => {
        try {
          await session.update(await this.license(message));
        } catch (error) { this.fail(error); }
      });
      session.addEventListener("keystatuseschange", () => {
        for (const status of session.keyStatuses.values()) {
          if (status === "internal-error" || status === "expired" || status === "output-restricted") this.fail(new Error(`the key is ${status}`));
        }
      });
      await session.generateRequest(initDataType, initData);
    }

    async open() {
      const audio = this.audio;
      const source = this.find();
      // The browser does not have to be waited for and then the engine, but whichever fails is told once.
      source.catch(() => {});
      if (window.WebKitMediaKeys) return this.openInPhone(await source);
      const access = await widevine?.catch(() => null);
      if (!access) throw NO_WIDEVINE;
      await audio.setMediaKeys(await access.createMediaKeys());
      audio.addEventListener("encrypted", (event) => this.unlock(event).catch((error) => this.fail(error)));
      const media = this.media = new MediaSource();
      const opened = event(media, "sourceopen");
      audio.src = URL.createObjectURL(media);
      const { head, header, pieces } = await this.index();
      await opened;
      if (!this.audio) return;
      this.pieces = pieces;
      this.buffer = media.addSourceBuffer(TYPE);
      media.duration = pieces.at(-1).end;
      await this.append(head.slice(0, header));
      await this.fill();
    }

    async index() {
      for (let size = 1 << 16; size <= 1 << 24; size *= 4) {
        const head = await this.bytes(0, size - 1);
        const found = layout(head);
        if (found) return { head, ...found };
      }
      throw new Error("this audio has no index");
    }

    // An iPhone only opens a whole song, with Apple's module, whose way to ask is older than that of the others.
    async openInPhone(source) {
      const audio = this.audio;
      const [{ pieces }, certificate] = await Promise.all([this.index(), fetch(source.certificate).then((answer) => answer.arrayBuffer())]);
      if (!this.audio) return;
      audio.webkitSetMediaKeys(new WebKitMediaKeys(FAIRPLAY));
      audio.addEventListener("webkitneedkey", ({ initData }) => {
        if (this.session) return;
        const session = this.session = audio.webkitKeys.createSession("audio/mp4", asked(initData, source.file, new Uint8Array(certificate)));
        if (!session) return this.fail(new Error("no session for the key"));
        session.addEventListener("webkitkeymessage", async ({ message }) => {
          try {
            session.update(new Uint8Array(await this.license(message)));
          } catch (error) { this.fail(error); }
        });
        session.addEventListener("webkitkeyerror", () => this.fail(new Error("the key was refused")));
      });
      audio.src = `data:application/vnd.apple.mpegurl;base64,${btoa(listed(source, pieces))}`;
    }

    async append(data) {
      const done = event(this.buffer, "updateend");
      this.buffer.appendBuffer(data);
      await done;
    }

    // Once taken it is not asked for again, though the browser counts it a little shorter: only a seek may need it anew.
    has(piece) {
      if (this.taken.has(piece)) return true;
      const { buffered } = this.audio;
      for (let i = 0; i < buffered.length; i++) {
        // The encoder's padding moves the ends a little.
        if (buffered.start(i) <= piece.start + 0.2 && buffered.end(i) >= piece.end - 0.2) return true;
      }
      return false;
    }

    // Keeps half a minute ahead of what is heard. The browser lets go of what was played.
    async fill() {
      if (this.busy || !this.buffer) return;
      this.busy = true;
      try {
        while (this.audio) {
          const now = this.audio.currentTime;
          const piece = this.pieces.find((piece) => piece.end > now && piece.start < now + AHEAD && !this.has(piece));
          if (!piece) {
            if (this.media.readyState === "open" && this.has(this.pieces.at(-1)) && now + AHEAD >= this.media.duration) this.media.endOfStream();
            break;
          }
          const data = await this.bytes(piece.from, piece.to);
          if (!this.audio) break;
          await this.append(data);
          this.taken.add(piece);
        }
      } catch (error) { this.fail(error); }
      this.busy = false;
    }

    end() {
      if (this !== current) return;
      // shortcut: two elements, so there are some milliseconds between songs; one buffer for both if gapless albums matter.
      if (!next?.ready) return this.say("ended");
      current = next;
      next = null;
      tell("advanced", current.id);
      current.tellReady();
      present();
      current.play();
      this.close();
    }

    close() {
      const audio = this.audio;
      if (!audio) return;
      this.audio = null;
      audio.pause();
      URL.revokeObjectURL(audio.src);
      audio.removeAttribute("src");
      audio.load();
      const closed = this.session?.close();
      closed?.catch(() => {});
    }
  }

  // What the system shows of the song, and its keys for it. Play and pause work by themselves.
  const session = navigator.mediaSession;
  const present = () => { if (session && current.about) session.metadata = new MediaMetadata(current.about); };
  for (const [action, name] of [["nexttrack", "next"], ["previoustrack", "previous"]]) {
    try { session?.setActionHandler(action, () => tell(name)); } catch { /* Unsupported on this device. */ }
  }

  window.surco = {
    load(song) {
      current?.close();
      next?.close();
      next = null;
      load = song.load;
      current = new Song(song);
      present();
    },
    preload(song) { next?.close(); next = new Song(song); },
    clear() { next?.close(); next = null; },
    source({ id, ...source }) { for (const song of [current, next]) if (song?.id === id) song.found?.(source); },
    play() { current?.play(); },
    pause() { current?.audio?.pause(); },
    seek({ position }) { if (current?.audio) current.audio.currentTime = position / 1000; },
    // An iPhone's own list of speakers and TVs, for all that plays here.
    routes() { (current?.audio ?? new Audio()).webkitShowPlaybackTargetPicker(); },
    volume(to) {
      volume = to.volume;
      for (const song of [current, next]) if (song?.audio) song.audio.volume = volume;
    },
  };

  setInterval(() => {
    const audio = current?.audio;
    if (audio && !audio.paused && audio.readyState > 2) tell("position", Math.round(audio.currentTime * 1000));
  }, 500);
  // Once the browser takes what is told.
  const opening = setInterval(() => {
    if (!window.surcoTell) return;
    clearInterval(opening);
    tell("open");
  }, 20);
})();
