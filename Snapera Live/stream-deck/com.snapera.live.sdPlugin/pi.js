// The button's settings page in the Stream Deck app: what it does and to
// what, picked from what Snapera Live has (or typed, when Snapera isn't
// running).
var socket = null;
var context = null;
var settings = { kind: "trigger", name: "", mode: "flip" };
// (Not called "status": that name is the window's own, and keeps only text.)
var found = null;

function $(id) { return document.getElementById(id); }

function save() {
  if (socket && socket.readyState === 1) {
    socket.send(JSON.stringify({ event: "setSettings", context: context, payload: settings }));
  }
}

function option(select, value, text) {
  var o = document.createElement("option");
  o.value = value;
  o.textContent = text;
  select.appendChild(o);
}

function fill() {
  var kind = Snapera.kind(settings.kind);
  // What it does.
  var kinds = $("kind");
  kinds.innerHTML = "";
  for (var i = 0; i < Snapera.KINDS.length; i++) option(kinds, Snapera.KINDS[i].id, Snapera.KINDS[i].name);
  kinds.value = kind.id;
  // What to: Snapera's list, or a box to type in.
  var names = $("name");
  var list = found ? found[kind.list] || [] : null;
  names.innerHTML = "";
  if (list) {
    option(names, "", list.length ? "Pick one…" : "(none in Snapera yet)");
    var picked = false;
    for (var j = 0; j < list.length; j++) {
      var item = typeof list[j] === "string" ? { name: list[j] } : list[j];
      option(names, item.name, item.shown || item.name);
      if (item.name === settings.name) picked = true;
    }
    if (settings.name && !picked) option(names, settings.name, settings.name + " (not in Snapera now)");
    names.value = settings.name || "";
  }
  names.classList.toggle("hidden", !list);
  $("typed").classList.toggle("hidden", !!list);
  $("typed").value = settings.name || "";
  // Each press: for things that are on or off.
  var modes = $("mode");
  modes.innerHTML = "";
  if (kind.onOff) {
    option(modes, "flip", kind.words[0] === "on" ? "Turns it on or off" : "Shows or hides it");
    option(modes, "on", kind.words[0] === "on" ? "Turns it on" : "Shows it");
    option(modes, "off", kind.words[0] === "on" ? "Turns it off" : "Hides it");
    modes.value = settings.mode || "flip";
  }
  $("moderow").classList.toggle("hidden", !kind.onOff);
}

function look() {
  var note = $("status");
  note.textContent = "Asking Snapera Live…";
  note.className = "note";
  Snapera.status(function (error, answer) {
    found = error ? null : answer;
    if (error) {
      note.textContent = error + ". Start Snapera Live; in it, Triggers, \"Keys and other programs\": turn on Stream Deck. Until then, type the name.";
      note.className = "note bad";
    } else {
      note.textContent = "Snapera Live " + (answer.version || "") + (answer.avatar ? ", avatar " + answer.avatar : "") + ". Scenes, props and switches are this avatar's.";
    }
    fill();
  });
}

function connectElgatoStreamDeckSocket(port, uuid, registerEvent, info, actionInfo) {
  context = uuid;
  try {
    var given = JSON.parse(actionInfo).payload.settings || {};
    for (var k in given) settings[k] = given[k];
  } catch (e) {}
  socket = new WebSocket("ws://127.0.0.1:" + port);
  socket.onopen = function () { socket.send(JSON.stringify({ event: registerEvent, uuid: uuid })); };
  fill();
  look();
}

$("kind").addEventListener("change", function () {
  settings.kind = this.value;
  settings.name = "";
  settings.mode = "flip";
  fill();
  save();
});
$("name").addEventListener("change", function () { settings.name = this.value; save(); });
$("typed").addEventListener("input", function () { settings.name = this.value; save(); });
$("mode").addEventListener("change", function () { settings.mode = this.value; save(); });
$("again").addEventListener("click", look);
