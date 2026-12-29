# Checks the plugin in a browser without a Stream Deck: a stand-in for the
# Stream Deck app (its WebSocket) and for Snapera (its local address).
# Needs Python with Playwright, and Chrome. Run: python check.py
# (Snapera must not be running: this takes its address, port 47633.)
import json, threading, time, sys
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from playwright.sync_api import sync_playwright
import os
D=os.path.join(os.path.dirname(os.path.abspath(__file__)), "com.snapera.live.sdPlugin")
asked=[]; state={"mug":False}
class H(BaseHTTPRequestHandler):
    def log_message(self,*a): pass
    def do_GET(self):
        asked.append(self.path)
        if self.path=="/status":
            body=json.dumps({"app":"Snapera Live","version":"1.17.0","avatar":"Potato","triggers":["Wave hello"],"scenes":["Desk"],
              "props":[{"name":"Mug","on":state["mug"]}],"animations":["Wave"],"avatars":["Potato"],
              "switches":[{"name":"帽子オフ","shown":"Hat off (帽子オフ)","on":True}],"pieces":[]})
            ctype="application/json"
        else:
            if self.path.startswith("/prop/Mug"): state["mug"]=not state["mug"]
            body="Sent to Snapera"; ctype="text/plain"
        b=body.encode(); self.send_response(200); self.send_header("Content-Type",ctype+"; charset=utf-8")
        self.send_header("Access-Control-Allow-Origin","*"); self.send_header("Content-Length",str(len(b))); self.end_headers(); self.wfile.write(b)
srv=ThreadingHTTPServer(("127.0.0.1",47633),H); threading.Thread(target=srv.serve_forever,daemon=True).start()
FAKE="""
window.__sent=[]; window.__sockets=[];
window.WebSocket=function(url){ this.url=url; this.readyState=1; var s=this; window.__sockets.push(s);
  this.send=function(t){ window.__sent.push(JSON.parse(t)); };
  setTimeout(function(){ s.onopen && s.onopen(); },10); };
window.__deliver=function(m){ window.__sockets[0].onmessage({data: JSON.stringify(m)}); };
"""
ok=True
def check(c,msg):
    global ok
    print(("PASS " if c else "FAIL ")+msg); ok = ok and c
with sync_playwright() as p:
    b=p.chromium.launch(executable_path="/usr/bin/google-chrome", args=["--allow-file-access-from-files"])
    pg=b.new_page(); pg.add_init_script(FAKE)
    errs=[]; pg.on("pageerror", lambda e: errs.append(str(e)))
    pg.goto("file://"+D+"/plugin.html")
    pg.evaluate("connectElgatoStreamDeckSocket(28196,'PLUGIN','registerPlugin','{}')")
    time.sleep(0.2)
    sent=lambda: pg.evaluate("window.__sent")
    check(sent()[0]=={"event":"registerPlugin","uuid":"PLUGIN"}, "registers")
    pg.evaluate("__deliver({event:'willAppear',context:'K1',payload:{settings:{kind:'prop',name:'Mug',mode:'flip'}}})")
    pg.evaluate("__deliver({event:'willAppear',context:'K2',payload:{settings:{kind:'trigger',name:'Wave hello'}}})")
    pg.evaluate("__deliver({event:'willAppear',context:'K3',payload:{settings:{kind:'switch',name:'帽子オフ',mode:'off'}}})")
    time.sleep(0.6)
    s=sent()
    check({"event":"setTitle","context":"K1","payload":{"title":"Mug","target":0}} in s, "title is the name")
    states=[m for m in s if m["event"]=="setState"]
    check(any(m["context"]=="K3" and m["payload"]["state"]==1 for m in states), "a switch that's on lights up")
    check(all(not(m["context"]=="K1" and m["payload"]["state"]==1) for m in states), "a hidden prop isn't lit")
    pg.evaluate("__deliver({event:'keyDown',context:'K1',payload:{settings:{kind:'prop',name:'Mug',mode:'flip'}}})")
    time.sleep(0.8)
    check("/prop/Mug" in asked, "pressing a prop button asks /prop/Mug")
    s=sent(); last=[m for m in s if m["event"]=="setState" and m["context"]=="K1"][-1]
    check(last["payload"]["state"]==1, "and the button lights once it's shown")
    pg.evaluate("__deliver({event:'keyDown',context:'K2',payload:{settings:{kind:'trigger',name:'Wave hello'}}})")
    pg.evaluate("__deliver({event:'keyDown',context:'K3',payload:{settings:{kind:'switch',name:'帽子オフ',mode:'off'}}})")
    time.sleep(0.6)
    check("/trigger/Wave%20hello" in asked, "a trigger button asks /trigger/Wave%20hello")
    check("/switch/%E5%B8%BD%E5%AD%90%E3%82%AA%E3%83%95/off" in asked, "a switch button with Off asks /switch/<name>/off")
    check({"event":"showOk","context":"K2"} in sent(), "a trigger press shows the tick")
    pg.evaluate("__deliver({event:'keyDown',context:'K4',payload:{settings:{kind:'scene',name:''}}})")
    time.sleep(0.2)
    check({"event":"showAlert","context":"K4"} in sent(), "a button with nothing picked shows the warning")
    srv.shutdown(); srv.server_close(); time.sleep(0.2)
    pg.evaluate("__deliver({event:'keyDown',context:'K2',payload:{settings:{kind:'trigger',name:'Wave hello'}}})")
    time.sleep(3.2)
    check([m for m in sent() if m["event"]=="showAlert" and m["context"]=="K2"]!=[], "Snapera not running: the warning")
    check(errs==[], "no script errors: %s"%errs)
    # The settings page, with Snapera running again.
    srv=ThreadingHTTPServer(("127.0.0.1",47633),H); threading.Thread(target=srv.serve_forever,daemon=True).start()
    pi=b.new_page(viewport={"width":360,"height":220}); pi.add_init_script(FAKE); perr=[]; pi.on("pageerror", lambda e: perr.append(str(e)))
    pi.goto("file://"+D+"/pi.html")
    pi.evaluate("""connectElgatoStreamDeckSocket(28196,'K9','registerPropertyInspector','{}', JSON.stringify({payload:{settings:{kind:'prop',name:'Mug',mode:'on'}}}))""")
    time.sleep(0.8)
    names=pi.evaluate("Array.from(document.querySelectorAll('#name option')).map(o=>o.textContent)")
    check("Mug" in names and pi.evaluate("document.getElementById('name').value")=="Mug", "the name list comes from Snapera and keeps the pick: %s"%names)
    check(pi.evaluate("document.getElementById('mode').value")=="on", "keeps Show")
    pi.screenshot(path=os.path.join(os.path.dirname(os.path.abspath(__file__)), "shots-pi_prop.png"))
    pi.select_option("#kind","switch"); time.sleep(0.1)
    pi.select_option("#name","帽子オフ"); time.sleep(0.1)
    last=[m for m in pi.evaluate("window.__sent") if m["event"]=="setSettings"][-1]
    check(last=={"event":"setSettings","context":"K9","payload":{"kind":"switch","name":"帽子オフ","mode":"flip"}}, "picking saves the settings: %s"%last)
    pi.screenshot(path=os.path.join(os.path.dirname(os.path.abspath(__file__)), "shots-pi_switch.png"))
    srv.shutdown(); srv.server_close()
    pi.click("#again"); time.sleep(3.2)
    check(not pi.is_hidden("#typed") and "isn't answering" in pi.inner_text("#status"), "Snapera not running: a box to type in, and why")
    pi.screenshot(path=os.path.join(os.path.dirname(os.path.abspath(__file__)), "shots-pi_off.png"))
    check(perr==[], "no script errors on the settings page: %s"%perr)
    b.close()
print("ALL PASS" if ok else "SOME FAILED")
