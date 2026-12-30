"use strict";
// Runs only in the hidden player. A phone may put it there more than once.
if (window === top && location.host === "www.deezer.com" && !window.surco) (() => {
  // Deezer checks this before mounting the ad player and again before interrupting a song. On the phone the
  // player may already exist. Leave the account, playback limits and the separate sign-in page alone.
  const filter = (player) => {
    if (typeof player?.isAdvertisingAllowed === "function") Reflect.set(player, "isAdvertisingAllowed", () => false);
  };
  if (window.dzPlayer) filter(dzPlayer);
  else if (!("dzPlayer" in window)) {
    Object.defineProperty(window, "dzPlayer", {
      configurable: true, enumerable: true,
      set(player) {
        Object.defineProperty(window, "dzPlayer", { value: player, writable: true });
        filter(player);
      },
    });
  }

  // Deezer takes Linux on ARM with a touch screen for a phone that says it is a computer, and does not make its player
  // there. A television of 32 bits is one too.
  if (/arm/.test(navigator.platform)) Object.defineProperty(navigator, "platform", { configurable: true, value: "Linux x86_64" });

  // An iPhone only has this one, which asks for what plays to stay in it.
  if (!window.MediaSource && window.ManagedMediaSource) {
    window.MediaSource = ManagedMediaSource;
    const { get, set } = Object.getOwnPropertyDescriptor(HTMLMediaElement.prototype, "src");
    Object.defineProperty(HTMLMediaElement.prototype, "src", { get, set(url) { this.disableRemotePlayback = true; set.call(this, url); } });
  }

  // The song that was asked for, the one that follows it, and how it was the last time.
  let song = null, next = null, last = {}, volume = 1;
  const maxLooks = 150; // Fifteen seconds, before the engine's load timeout.
  const tell = (name, value) => surcoTell(JSON.stringify({ load: song?.load ?? 0, name, value }));

  const open = (id, quality, more) => {
    // The player itself lowers it to what the account can hear and the song has.
    if (quality) dzPlayer.control.setAudioQuality?.(quality);
    dzPlayer.loadTracks({ type: "track", id, index: 0, context: { ID: id, TYPE: "song_page" }, ...more });
  };
  // One that is not in this country is played by another, which remembers whose place it has.
  const on = (id) => String(dzPlayer.getSongId()) === id || String(dzPlayer.getCurrentSong("SNG_ID_ORIGIN")) === id;
  const at = () => Number(dzPlayer.getPosition()) || 0;
  // Until it sounds it says how long the song is, also where only a part of it is given.
  const length = () => Math.min(Number(dzPlayer.getDuration()) || 0, dzPlayer.isLimited() ? 30 : Infinity);
  const go = (seconds) => dzPlayer.control.seek(Math.min(seconds / length(), 1));
  const ready = () => tell("ready", Math.round(length() * 1000));

  // A break may already have been queued when the web view got the script. Its audio can be separate from the
  // music, even on an element outside the document. Silence it before play and restore the mute setting on reuse.
  let interrupted = false;
  const advert = () => {
    const type = window.dzPlayer?.getPlayerType?.();
    return ["ads", "jingle", "triton_ads"].includes(type) ? type : null;
  };
  const sounding = new Set(), muted = new WeakMap(), begin = HTMLMediaElement.prototype.play;
  const silence = (one) => {
    if (!muted.has(one)) muted.set(one, one.muted);
    one.muted = true;
  };
  const watch = (one) => {
    if (!(one instanceof HTMLMediaElement)) return;
    sounding.forEach((other) => other.paused && sounding.delete(other));
    sounding.add(one);
    if (advert() || one.closest(".jinglePlayer, #adContainer")) silence(one);
  };
  HTMLMediaElement.prototype.play = function () {
    if (muted.has(this)) {
      this.muted = muted.get(this);
      muted.delete(this);
    }
    watch(this);
    return begin.call(this);
  };
  document.addEventListener("play", ({ target }) => watch(target), true);
  document.querySelectorAll("audio, video").forEach((one) => { if (!one.paused) watch(one); });

  function stopMuted() {
    sounding.forEach((one) => { if (muted.has(one) && !one.paused) one.pause(); });
  }

  function skipBreak() {
    const type = advert();
    if (!type) return false;
    sounding.forEach((one) => { if (!one.paused) silence(one); });
    if (interrupted) return true;
    interrupted = true;
    // Creatives in another origin cannot be muted by the page.
    document.querySelectorAll("#adContainer iframe").forEach((frame) => frame.remove());
    dzPlayer.control.setVolume(0);
    if (song?.ready && !song.over) {
      Object.assign(song, { position: song.at, ready: false, sounded: false, looks: 0 });
      tell("buffering");
    }
    // The regular ad player has already moved its queue index back. Triton leaves that to stopAudioAds.
    // Calling it twice would skip a song. If unavailable, keep the break silent until Deezer returns.
    try {
      dzPlayer.stopAudioAds?.(type !== "triton_ads");
    } catch { return true; }
    if (!advert()) stopMuted();
    return true;
  }
  window.addEventListener("sasVideoStart", () => queueMicrotask(skipBreak));

  const busy = () => interrupted || advert() !== null;
  const start = () => {
    dzPlayer.control.setVolume(song.position || !song.play ? 0 : volume);
    open(song.id, song.quality, { autoplay: song.play });
  };

  window.surco = {
    load({ id, load, position, play, quality }) {
      next = null;
      last = {};
      song = { id, load, position: position / 1000, play, quality, looks: 0, pending: busy() };
      if (!song.pending) start();
    },
    preload({ id, quality }) {
      if (!song?.ready || busy()) return;
      surco.clear();
      next = { id, quality };
      open(id, quality, { autoplay: false, addQueue: true });
    },
    clear() {
      if (next && !busy() && dzPlayer.getNbSongs() > dzPlayer.getIndexSong() + 1) dzPlayer.removeTracks(dzPlayer.getIndexSong() + 1, 1);
      next = null;
    },
    play() {
      if (!song) return;
      // From its start again.
      if (song.over) return surco.load({ ...song, position: 0, play: true });
      song.play = true;
      if (busy()) return;
      if (song.sounded) dzPlayer.control.play();
      // Its place is only sure once it sounds.
      else {
        Object.assign(song, { ready: false, looks: 0 });
        if (song.position) dzPlayer.control.setVolume(0);
      }
    },
    pause() {
      if (!song) return;
      song.play = false;
      if (!busy()) dzPlayer.control.pause();
    },
    seek({ position }) {
      if (!song) return;
      song.position = position / 1000;
      if (!song.ready) return;
      song.at = song.position;
      if (!busy() && song.sounded) go(song.position);
    },
    // An iPhone's own list of speakers and TVs, for all that plays here.
    routes() {
      ([...sounding].at(-1) ?? new Audio()).webkitShowPlaybackTargetPicker();
    },
    volume(to) {
      volume = to.volume;
      if (!busy() && (!song || song.ready)) dzPlayer.control.setVolume(volume);
    },
  };

  // Whether the song is there, and sounds from its place if it has to.
  function begins() {
    const looks = song.looks;
    // Something of Deezer's own may have taken its place.
    if (!on(song.id)) return looks % 15 === 14 && open(song.id, song.quality, { autoplay: song.play }), false;
    if (dzPlayer.isLoading() || !length()) return false;
    if (song.position >= length()) song.position = 0;
    // The audio only comes with the first time it plays, and a place asked for before is lost: it goes there without a sound.
    if (song.play && !dzPlayer.isPlaying()) return looks % 5 === 0 && dzPlayer.control.play(), false;
    if (song.play && Math.abs(at() - song.position) > 3) return looks % 5 === 0 && go(song.position), false;
    if (!song.play && dzPlayer.isPlaying()) dzPlayer.control.pause();
    dzPlayer.control.setVolume(volume);
    return true;
  }

  function wait(failure) {
    if (++song.looks > maxLooks) {
      tell(failure);
      song = null;
    }
  }

  function look() {
    if (skipBreak()) {
      // A player stuck in a break cannot load even a different song. Let the engine retry in a fresh page.
      if (song && !song.over) wait("stalled");
      return;
    }
    if (interrupted) {
      interrupted = false;
      stopMuted();
      if (song) song.looks = 0;
    }
    if (!song || song.over) return;
    if (song.pending) {
      song.pending = false;
      start();
      return;
    }
    // A break can move the queue before the next song's details arrive. Never seek that song to the old position.
    const index = dzPlayer.getIndexSong();
    const advancing = next && index === song.index + 1;
    if (advancing && on(next.id)) {
      if (dzPlayer.isLoading() || !length()) return wait("failed");
      song = { ...song, ...next, index, position: 0, at: 0, ready: true, looks: 0 };
      next = null;
      last = {};
      if (!song.play) dzPlayer.control.pause();
      dzPlayer.control.setVolume(volume);
      tell("advanced", song.id);
      ready();
      return;
    }
    if (!song.ready) {
      if (advancing || !begins()) return wait("failed");
      song = { ...song, ready: true, index, at: song.position, looks: 0 };
      ready();
      return;
    }
    // What its player notes of each song for Deezer's own log, once it has begun to read it.
    const format = dzPlayer.logTrack?.media?.format;
    if (format && format !== last.format && on(song.id)) tell("format", last.format = format);
    const playing = dzPlayer.isPlaying();
    // Deezer goes on by itself with what it would play, but what follows is up to the engine. Or it stops at the start.
    if (!on(song.id) || (song.play && !playing && at() < 1 && song.at > length() - 2)) {
      dzPlayer.control.pause();
      tell("ended");
      song.over = true;
      return;
    }
    if (playing !== last.playing) tell(playing ? "playing" : "paused");
    if (playing && Math.abs(at() - (last.at ?? -1)) >= 0.5) {
      last.at = at();
      tell("position", Math.round(last.at * 1000));
    }
    last.playing = playing;
    if (playing) Object.assign(song, { at: at(), sounded: true });
  }

  // WebKit supplies the iPhone's lock screen directly. A late break must not replace the song or its timeline there.
  const session = navigator.mediaSession;
  if (session) {
    const metadata = Object.getOwnPropertyDescriptor(Object.getPrototypeOf(session), "metadata");
    if (metadata?.set) Reflect.defineProperty(session, "metadata", {
      configurable: true, get: metadata.get,
      set(value) {
        if (advert()) return;
        // Deezer gives a picture for a corner, and a locked phone shows it as wide as its screen.
        if (value) value.artwork = value.artwork.map(({ src }) => ({ src: src.replace(/\d+x\d+(?=[^/]*$)/, "1000x1000"), sizes: "1000x1000" }));
        metadata.set.call(this, value);
      },
    });
    const position = session.setPositionState?.bind(session);
    if (position) Reflect.set(session, "setPositionState", (...args) => { if (!advert()) position(...args); });
  }
  // The engine owns the queue. A web view can support only some of the media keys.
  if (session?.setActionHandler) {
    const handle = session.setActionHandler.bind(session);
    for (const [action, name] of [["nexttrack", "next"], ["previoustrack", "previous"]]) {
      try { handle(action, () => tell(name)); } catch { /* Unsupported on this device. */ }
    }
    // An iPhone puts the jumps of ten seconds in the place of the songs before and after.
    const ours = ["nexttrack", "previoustrack", "seekbackward", "seekforward"];
    Reflect.set(session, "setActionHandler", (action, does) => {
      if (!advert() && !ours.includes(action)) handle(action, does);
    });
  }

  // It begins with a list of its own, which would take the place of a song that came before.
  let waited = 0;
  const waiting = setInterval(() => {
    if (!window.dzPlayer?.user_status || !dzPlayer.playerLoaded || (!dzPlayer.getNbSongs() && ++waited < 40)) return;
    clearInterval(waiting);
    // Some web views see a placeholder before the player finishes loading.
    filter(dzPlayer);
    setInterval(look, 100);
    tell("open");
  }, 50);
})();
