#!/usr/bin/env python3
"""A replaying stand-in for a Fluxer server, for testing FluxCtrl on a phone (development tool).

  fluxmock.py <port> <recording.json>

Serves what tools/fluxrec.py recorded from a throwaway test server on 127.0.0.1:<port>: instance
discovery, the API answers and the Gateway (Hello, the recorded Ready and what followed, heartbeat
acks). Sign-in first asks for a real ALTCHA proof of work (PBKDF2-SHA256, Fluxer's default cost) and
checks the answer. Sent messages, reactions and typing are echoed back as Gateway events, and
  curl 'http://127.0.0.1:<port>/mock/say?channel=ID&user=ID&text=hi'
  curl 'http://127.0.0.1:<port>/mock/typing?channel=ID&user=ID'
  curl 'http://127.0.0.1:<port>/mock/ring?channel=ID&user=ID'
make someone else write, type or call (for notifications). Binds to 127.0.0.1 only."""
import base64, hashlib, hmac, json, os, socket, sys, threading, time, urllib.parse
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

PORT, REC = int(sys.argv[1]), json.load(open(sys.argv[2]))
HTTP = REC["http"]
# The frames of the last session: from its READY on.
frames = REC["gateway"]
last_ready = max(i for i, f in enumerate(frames) if '"t":"READY"' in f or '"t": "READY"' in f)
SESSION = [json.loads(f) for f in frames[last_ready:] if json.loads(f).get("op") == 0]
READY = SESSION[0]["d"]
ME = READY["user"]
CLIENTS = []
LOCK = threading.Lock()
SEQ = [100]
EPOCH = 1420070400000
SECRET = os.urandom(16)

def snowflake():
    return str(((int(time.time() * 1000) - EPOCH) << 22) | (int.from_bytes(os.urandom(2), "big") & 0x3FFFFF))

def now_iso():
    return time.strftime("%Y-%m-%dT%H:%M:%S.000Z", time.gmtime())

def dispatch(t, d):
    with LOCK:
        SEQ[0] += 1
        msg = json.dumps({"op": 0, "t": t, "s": SEQ[0], "d": d})
        for c in list(CLIENTS):
            try: c.send(msg)
            except Exception: CLIENTS.remove(c)

def user(uid):
    for u in READY.get("users", []):
        if u["id"] == uid: return u
    return {"id": uid, "username": "someone", "discriminator": "0000", "global_name": None, "avatar": None, "flags": 0}

def guild_of(cid):
    for g in READY.get("guilds", []):
        for c in g.get("channels", []):
            if c["id"] == cid: return g["id"]
    return None

# ---------------------------------------------------------------- ALTCHA (Fluxer's default: cost 5000)
def challenge():
    nonce, salt = os.urandom(16), os.urandom(16)
    counter = 300 + int.from_bytes(os.urandom(2), "big") % 400
    key = hashlib.pbkdf2_hmac("sha256", nonce + counter.to_bytes(4, "big"), salt, 5000, 32)
    params = {"algorithm": "PBKDF2/SHA-256", "nonce": nonce.hex(), "salt": salt.hex(), "cost": 5000, "keyLength": 32, "keyPrefix": key[:16].hex(), "expiresAt": int(time.time()) + 600}
    sig = hmac.new(SECRET, json.dumps(params, sort_keys=True).encode(), "sha256").hexdigest()
    return {"parameters": params, "signature": sig}

def check(token):
    try:
        v = json.loads(base64.b64decode(token))
        p = v["challenge"]["parameters"]
        if hmac.new(SECRET, json.dumps(p, sort_keys=True).encode(), "sha256").hexdigest() != v["challenge"]["signature"]: return False
        key = hashlib.pbkdf2_hmac("sha256", bytes.fromhex(p["nonce"]) + int(v["solution"]["counter"]).to_bytes(4, "big"), bytes.fromhex(p["salt"]), p["cost"], p["keyLength"])
        return key.hex() == v["solution"]["derivedKey"] and key.hex().startswith(p["keyPrefix"])
    except Exception:
        return False

# ---------------------------------------------------------------- WebSocket
class Ws:
    def __init__(self, conn):
        self.c = conn; self.lock = threading.Lock(); self.buf = b""
    def need(self, n):
        while len(self.buf) < n:
            d = self.c.recv(65536)
            if not d: raise EOFError
            self.buf += d
        out, self.buf = self.buf[:n], self.buf[n:]; return out
    def recv(self):
        while True:
            h = self.need(2); op = h[0] & 0x0f; ln = h[1] & 0x7f; masked = h[1] & 0x80
            if ln == 126: ln = int.from_bytes(self.need(2), "big")
            elif ln == 127: ln = int.from_bytes(self.need(8), "big")
            mask = self.need(4) if masked else b"\0\0\0\0"
            data = bytes(b ^ mask[i % 4] for i, b in enumerate(self.need(ln)))
            if op == 8: raise EOFError
            if op == 9:
                self.raw(0x8A, data); continue
            if op in (1, 2): return data.decode()
    def raw(self, first, p):
        n = len(p)
        hdr = bytes([first]) + (bytes([n]) if n < 126 else bytes([126]) + n.to_bytes(2, "big") if n < 65536 else bytes([127]) + n.to_bytes(8, "big"))
        with self.lock: self.c.sendall(hdr + p)
    def send(self, text):
        self.raw(0x81, text.encode())

def gateway(conn):
    ws = Ws(conn)
    ws.send(json.dumps({"op": 10, "d": {"heartbeat_interval": 41250}}))
    try:
        while True:
            v = json.loads(ws.recv())
            op = v.get("op")
            if op == 1:
                ws.send(json.dumps({"op": 11}))
            elif op in (2, 6):
                for i, f in enumerate(SESSION):
                    f = dict(f); f["s"] = i + 1
                    ws.send(json.dumps(f))
                with LOCK:
                    CLIENTS.append(ws); SEQ[0] = max(SEQ[0], len(SESSION))
            elif op == 3:
                dispatch("SESSIONS_REPLACE", [{"session_id": "all", "status": v["d"].get("status", "online"), "afk": False, "mobile": True}])
    except Exception:
        pass
    with LOCK:
        if ws in CLIENTS: CLIENTS.remove(ws)

# ---------------------------------------------------------------- HTTP
def store_message(cid, m):
    key = f"GET /api/v1/channels/{cid}/messages?limit=50"
    old = json.loads(base64.b64decode(HTTP[key]["body"])) if key in HTTP else []
    old.insert(0, m)
    HTTP[key] = {"status": 200, "type": "application/json", "body": base64.b64encode(json.dumps(old).encode()).decode()}

def make_message(cid, author, content, nonce=None, ref=None, attachments=()):
    m = {"id": snowflake(), "channel_id": cid, "author": author, "type": 19 if ref else 0, "flags": 0, "content": content, "timestamp": now_iso(), "edited_timestamp": None, "pinned": False, "mention_everyone": False, "tts": False, "mentions": [], "mention_roles": [], "embeds": [], "attachments": list(attachments), "stickers": [], "reactions": []}
    if nonce is not None: m["nonce"] = nonce
    if ref: m["message_reference"] = {"channel_id": cid, "message_id": ref, "type": 0}
    for tok in content.split("<@")[1:]:
        uid = tok.split(">")[0].lstrip("!")
        if uid.isdigit(): m["mentions"].append(user(uid) if uid != ME["id"] else ME)
    g = guild_of(cid)
    if g: m["guild_id"] = g
    return m

class H(BaseHTTPRequestHandler):
    protocol_version = "HTTP/1.1"
    def log_message(self, *a): pass
    def reply(self, status, body=b"", ctype="application/json"):
        if isinstance(body, (dict, list)): body = json.dumps(body).encode()
        self.send_response(status)
        self.send_header("Content-Type", ctype)
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        if self.command != "HEAD": self.wfile.write(body)
    def body(self):
        n = int(self.headers.get("Content-Length") or 0)
        return self.rfile.read(n) if n else b""
    def handle_any(self):
        if self.headers.get("Upgrade", "").lower() == "websocket":
            key = self.headers["Sec-WebSocket-Key"]
            acc = base64.b64encode(hashlib.sha1((key + "258EAFA5-E914-47DA-95CA-C5AB0DC85B11").encode()).digest()).decode()
            self.wfile.write(f"HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Accept: {acc}\r\n\r\n".encode())
            self.wfile.flush()
            gateway(self.connection)
            self.close_connection = True
            return
        u = urllib.parse.urlparse(self.path); q = dict(urllib.parse.parse_qsl(u.query))
        raw = self.body()
        m, p = self.command, u.path
        if p.startswith("/mock/"):
            cid, uid = q.get("channel", ""), q.get("user", "")
            if p == "/mock/say":
                msg = make_message(cid, user(uid), q.get("text", "Hello"))
                store_message(cid, msg); dispatch("MESSAGE_CREATE", dict(msg, channel_type=0))
            elif p == "/mock/typing":
                dispatch("TYPING_START", {"channel_id": cid, "user_id": uid, "timestamp": int(time.time()), "guild_id": guild_of(cid)})
            elif p == "/mock/ring":
                dispatch("CALL_CREATE", {"channel_id": cid, "message_id": snowflake(), "region": None, "ringing": [ME["id"]], "voice_states": [{"user_id": uid, "channel_id": cid, "connection_id": "c1", "guild_id": None, "self_mute": False, "self_deaf": False, "self_video": False, "mute": False, "deaf": False}]})
            return self.reply(200, {"ok": True})
        if m == "POST" and p == "/api/v1/auth/login":
            tok = self.headers.get("X-Captcha-Token")
            if not tok or not check(tok):
                return self.reply(400, {"code": "CAPTCHA_REQUIRED" if not tok else "INVALID_CAPTCHA", "message": "Captcha required", "captcha_provider": "altcha", "altcha_challenge": challenge()})
            rec = HTTP.get("POST /api/v1/auth/login")
            if rec: return self.reply(rec["status"], base64.b64decode(rec["body"]), rec["type"])
            return self.reply(200, {"token": "flx_mock", "user_id": ME["id"], "user": ME})
        if m == "POST" and p.startswith("/api/v1/channels/") and p.endswith("/messages"):
            cid = p.split("/")[4]
            ctype = self.headers.get("Content-Type", "")
            atts = []
            if ctype.startswith("multipart/"):
                part = raw.split(b'name="payload_json"', 1)[1].split(b"\r\n\r\n", 1)[1].split(b"\r\n--", 1)[0]
                body = json.loads(part)
                for i, a in enumerate(body.get("attachments", [])):
                    atts.append({"id": snowflake(), "filename": a.get("filename", "file"), "content_type": "application/octet-stream", "size": 1, "url": None, "proxy_url": None, "flags": 0, "expired": True})
            else:
                body = json.loads(raw or b"{}")
            msg = make_message(cid, ME, body.get("content") or "", body.get("nonce"), (body.get("message_reference") or {}).get("message_id"), atts)
            store_message(cid, msg)
            dispatch("MESSAGE_CREATE", dict(msg, channel_type=0))
            return self.reply(200, msg)
        if "/reactions/" in p and p.endswith("/@me"):
            parts = p.split("/")
            cid, mid, emoji = parts[4], parts[6], urllib.parse.unquote(parts[8])
            e = {"id": emoji.split(":")[1], "name": emoji.split(":")[0]} if ":" in emoji else {"id": None, "name": emoji}
            dispatch("MESSAGE_REACTION_ADD" if m == "PUT" else "MESSAGE_REACTION_REMOVE", {"user_id": ME["id"], "channel_id": cid, "message_id": mid, "emoji": e, "guild_id": guild_of(cid)})
            return self.reply(204)
        if m in ("GET", "HEAD"):
            rec = HTTP.get(f"GET {self.path}")
            if rec:
                return self.reply(rec["status"], base64.b64decode(rec["body"]), rec["type"])
            if "/messages" in p or p.endswith("/mentions") or p.endswith("/saved-messages"):
                return self.reply(200, [])
            if "/threads/search" in p:
                return self.reply(200, {"threads": [], "members": [], "has_more": False, "total_results": 0})
            return self.reply(404, {"code": "NOT_FOUND", "message": "Not found."})
        if m == "POST" and p == "/api/v1/users/@me/mobile-devices":
            return self.reply(200, {"device_id": "0" * 32})
        if m == "DELETE" and "/messages/" in p:
            parts = p.split("/")
            dispatch("MESSAGE_DELETE", {"id": parts[6], "channel_id": parts[4], "guild_id": guild_of(parts[4])})
            return self.reply(204)
        rec = HTTP.get(f"{m} {self.path}")
        if rec:
            return self.reply(rec["status"], base64.b64decode(rec["body"]), rec["type"])
        return self.reply(200, {})
    do_GET = do_POST = do_PUT = do_PATCH = do_DELETE = do_HEAD = handle_any

ThreadingHTTPServer(("127.0.0.1", PORT), H).serve_forever()
