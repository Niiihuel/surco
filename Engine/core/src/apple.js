"use strict";
// Plays with MusicKit, the player of Apple's own site, which opens its locked audio with the module of the browser. Runs
// only in the hidden page.
if (window === top && location.host === "music.apple.com" && !window.surco) (() => {
  let kit = null, song = null, volume = 1;
  const tell = (name, value) => surcoTell(JSON.stringify({ load: song?.load ?? 0, name, value }));
  const fail = (asked, error) => {
    if (asked !== song) return;
    // Without an account only the store of the country where the device is plays.
    const away = !kit.isAuthorized && error?.errorCode === "CONTENT_EQUIVALENT";
    // Only a text is for the user.
    const said = typeof error === "string" ? error : away && "Sign in to Apple Music to play this";
    tell("failed", said || { error: String(error?.message || error) });
  };
  const play = (asked) => Promise.resolve(kit.play()).catch((error) => fail(asked, error));
  const length = () => Math.round((kit.currentPlaybackDuration || 0) * 1000);
  // MusicKit's default store is localStorage, keyed by the developer token. The cookie alone does not authorize it.
  const userToken = (asked) => {
    if (asked?.token) return asked.token;
    const hit = document.cookie.split("; ").find((part) => part.startsWith("media-user-token="));
    return hit ? decodeURIComponent(hit.slice("media-user-token=".length)) : "";
  };
  const authorize = (asked) => {
    const token = userToken(asked);
    if (!token) return;
    try { kit.musicUserToken = token; } catch {}
    try { kit.updateUserTokenFromStorage?.(); } catch {}
  };
  const readyFor = async (asked) => {
    for (let i = 0; i < 25; i++) {
      authorize(asked);
      if (kit.isAuthorized) return;
      await new Promise((done) => setTimeout(done, 100));
    }
    throw "Sign in to Apple Music to play this";
  };

  // One at a time: a queue that is set late would take the place of the one that was asked for after it.
  let turn = Promise.resolve();
  const start = (asked) => turn = turn.then(async () => {
    if (asked !== song) return;
    await readyFor(asked);
    if (asked !== song) return;
    try { kit.storefrontId = asked.storefront; } catch {}
    await kit.setQueue({ song: asked.id, startPlaying: false });
    if (asked !== song) return;
    // Its length and its place are only known once it plays.
    if (asked.play || asked.position) await kit.play();
    if (asked !== song) return;
    if (asked.position) await kit.seekToTime(asked.position);
    if (!asked.play) kit.pause();
    const played = length();
    // A guest, or a player that could not open the locked stream, gets the 90 s preview.
    if (asked.duration > 120000 && played > 0 && played + 15000 < asked.duration) {
      throw new Error("Apple Music only opened the preview");
    }
    asked.ready = true;
    tell("ready", asked.duration || played || undefined);
    tell(asked.play ? "playing" : "paused");
  }).catch((error) => fail(asked, error));

  window.surco = {
    load({ id, load, position = 0, play: playing, storefront, token, duration = 0 }) {
      kit.pause();
      song = { id, load, storefront, token, duration, position: position / 1000, play: playing, ready: false, over: false };
      tell("buffering");
      start(song);
    },
    // The engine loads what follows when this one ends.
    preload() {},
    clear() {},
    play() {
      if (!song) return;
      if (song.over) return surco.load({ ...song, position: 0, play: true });
      song.play = true;
      if (song.ready) play(song);
    },
    pause() {
      if (!song) return;
      song.play = false;
      kit.pause();
    },
    seek({ position }) {
      if (!song) return;
      song.position = position / 1000;
      if (song.ready) kit.seekToTime(song.position).catch((error) => fail(song, error));
    },
    volume(to) {
      volume = to.volume;
      kit.volume = volume;
    },
  };

  function listen() {
    const states = MusicKit.PlaybackStates;
    kit.addEventListener("playbackStateDidChange", ({ state }) => {
      // What the one before says while this one loads is not of it.
      if (!song?.ready || song.over) return;
      if (state === states.playing) tell("playing");
      else if (state === states.paused) tell("paused");
      else if (state === states.waiting || state === states.stalled) tell("buffering");
      else if (state === states.ended || state === states.completed) {
        song.over = true;
        tell("ended");
      }
    });
    kit.addEventListener("mediaPlaybackError", (error) => fail(song, error));
    setInterval(() => {
      if (song?.ready && !song.over && kit.isPlaying) tell("position", Math.round(kit.currentPlaybackTime * 1000));
    }, 500);
  }

  // The site makes its player a while after it opens.
  const waiting = setInterval(() => {
    try { kit = window.MusicKit?.getInstance?.(); } catch { return; }
    if (!kit || !window.surcoTell) return;
    clearInterval(waiting);
    // A new profile of the browser only gets the preview until the page has been opened a second time.
    if (!localStorage.getItem("surco.warm")) {
      setTimeout(() => {
        localStorage.setItem("surco.warm", "1");
        location.reload();
      }, 5000);
      return;
    }
    listen();
    tell("open");
  }, 100);
})();
