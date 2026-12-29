// Shared by the plugin and its settings page: how to reach Snapera Live.
// (Plain older JavaScript on purpose: Stream Deck 5 and 6 have older
// browsers inside.)
var Snapera = (function () {
  var BASE = "http://127.0.0.1:47633";

  // What a button can do. `onOff`: shown or hidden, on or off.
  var KINDS = [
    { id: "trigger", name: "Set off a trigger", list: "triggers", onOff: false },
    { id: "scene", name: "Load a scene", list: "scenes", onOff: false },
    { id: "pose", name: "Take a scene's pose", list: "scenes", onOff: false },
    { id: "prop", name: "Show or hide a prop", list: "props", onOff: true, words: ["show", "hide"] },
    { id: "animation", name: "Play an animation", list: "animations", onOff: false },
    { id: "avatar", name: "Switch avatar", list: "avatars", onOff: false },
    { id: "switch", name: "Turn an avatar switch", list: "switches", onOff: true, words: ["on", "off"] },
    { id: "piece", name: "Show or hide an avatar piece", list: "pieces", onOff: true, words: ["show", "hide"] }
  ];

  function kind(id) {
    for (var i = 0; i < KINDS.length; i++) {
      if (KINDS[i].id === id) return KINDS[i];
    }
    return KINDS[0];
  }

  // The address that does what a button's settings say. `mode`: "flip",
  // "on" or "off".
  function address(settings) {
    var k = kind(settings.kind);
    var name = (settings.name || "").trim();
    if (!name) return null;
    var url = BASE + "/" + k.id + "/" + encodeURIComponent(name);
    if (k.onOff && settings.mode === "on") url += "/" + k.words[0];
    if (k.onOff && settings.mode === "off") url += "/" + k.words[1];
    return url;
  }

  // Asks Snapera; calls back with (error or null, text).
  function ask(url, done) {
    var stop = typeof AbortController !== "undefined" ? new AbortController() : null;
    var timer = setTimeout(function () { if (stop) stop.abort(); }, 2500);
    fetch(url, stop ? { signal: stop.signal } : {})
      .then(function (r) { return r.text().then(function (t) { return { ok: r.ok, text: t }; }); })
      .then(function (r) { clearTimeout(timer); done(r.ok ? null : "Snapera said " + r.text, r.text); })
      .catch(function () { clearTimeout(timer); done("Snapera Live isn't answering", ""); });
  }

  // What there is to pick from, and what's on (see Snapera's /status).
  function status(done) {
    ask(BASE + "/status", function (error, text) {
      if (error) return done(error, null);
      try { done(null, JSON.parse(text)); } catch (e) { done("Snapera Live is too old for this plugin: update it", null); }
    });
  }

  // Whether the thing a button is for is on, by the status (null: not a
  // thing that's on or off, or not there).
  function isOn(settings, status) {
    var k = kind(settings.kind);
    if (!k.onOff || !status) return null;
    var list = status[k.list] || [];
    var name = (settings.name || "").trim().toLowerCase();
    for (var i = 0; i < list.length; i++) {
      var item = list[i];
      if ((item.name || "").toLowerCase() === name || (item.shown || "").toLowerCase() === name) return !!item.on;
    }
    return null;
  }

  return { BASE: BASE, KINDS: KINDS, kind: kind, address: address, ask: ask, status: status, isOn: isOn };
})();

if (typeof module !== "undefined") module.exports = Snapera;
