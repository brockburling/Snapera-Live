// The plugin: Stream Deck starts it (plugin.html) and talks to it over a
// local WebSocket. A key press asks Snapera Live's local address for what
// the key is set to do; keys for things that are on or off light up while
// they're on.
var socket = null;
var keys = {}; // context -> settings
var polling = null;
var lastStatus = null;

function send(message) {
  if (socket && socket.readyState === 1) socket.send(JSON.stringify(message));
}

function showTitle(context, settings) {
  // Only a title of our own: what the user typed as the title wins.
  send({ event: "setTitle", context: context, payload: { title: settings.name || "", target: 0 } });
}

function light(context) {
  var on = Snapera.isOn(keys[context], lastStatus);
  send({ event: "setState", context: context, payload: { state: on ? 1 : 0 } });
}

function poll() {
  var any = false;
  for (var c in keys) {
    if (Snapera.kind(keys[c].kind).onOff) any = true;
  }
  if (!any) return;
  Snapera.status(function (error, status) {
    lastStatus = error ? null : status;
    for (var c in keys) light(c);
  });
}

function press(context) {
  var settings = keys[context] || {};
  var url = Snapera.address(settings);
  if (!url) {
    send({ event: "showAlert", context: context });
    return;
  }
  Snapera.ask(url, function (error) {
    if (error) {
      send({ event: "showAlert", context: context });
      return;
    }
    if (Snapera.kind(settings.kind).onOff) {
      setTimeout(poll, 250);
    } else {
      send({ event: "showOk", context: context });
    }
  });
}

function connectElgatoStreamDeckSocket(port, uuid, registerEvent, info) {
  socket = new WebSocket("ws://127.0.0.1:" + port);
  socket.onopen = function () {
    send({ event: registerEvent, uuid: uuid });
    if (!polling) polling = setInterval(poll, 1500);
  };
  socket.onmessage = function (message) {
    var data = JSON.parse(message.data);
    var context = data.context;
    var payload = data.payload || {};
    switch (data.event) {
      case "willAppear":
      case "didReceiveSettings":
        keys[context] = payload.settings || {};
        showTitle(context, keys[context]);
        light(context);
        poll();
        break;
      case "willDisappear":
        delete keys[context];
        break;
      case "keyDown":
        keys[context] = payload.settings || keys[context] || {};
        press(context);
        break;
    }
  };
}

if (typeof module !== "undefined") module.exports = { press: press, poll: poll, keys: keys };
