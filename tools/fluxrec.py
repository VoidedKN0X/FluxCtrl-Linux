#!/usr/bin/env python3
"""Recording proxy for testing FluxCtrl without a Fluxer server (development tool).

  fluxrec.py <listen-port> <upstream-port> <out.json>

Forwards HTTP and the Gateway WebSocket from 127.0.0.1:<listen-port> to a test Fluxer server on
127.0.0.1:<upstream-port>, rewriting the port in answers, and records every answer and every
Gateway frame from the server into <out.json> for tools/fluxmock.py to replay. Only use it with a
throwaway test server and test accounts."""
import base64, json, socket, sys, threading
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

LISTEN, UP, OUT = int(sys.argv[1]), int(sys.argv[2]), sys.argv[3]
REC = {"http": {}, "gateway": []}
LOCK = threading.Lock()
A, B = f"127.0.0.1:{UP}".encode(), f"127.0.0.1:{LISTEN}".encode()

def save():
    with LOCK:
        with open(OUT, "w") as f:
            json.dump(REC, f)

def frames(data):
    """Unmasked server frames → (opcode, payload) list, and the rest."""
    out = []
    while len(data) >= 2:
        op = data[0] & 0x0f; ln = data[1] & 0x7f; i = 2
        if ln == 126:
            if len(data) < 4: break
            ln = int.from_bytes(data[2:4], "big"); i = 4
        elif ln == 127:
            if len(data) < 10: break
            ln = int.from_bytes(data[2:10], "big"); i = 10
        if len(data) < i + ln: break
        out.append((op, data[i:i + ln])); data = data[i + ln:]
    return out, data

class H(BaseHTTPRequestHandler):
    protocol_version = "HTTP/1.1"
    def log_message(self, *a): pass
    def relay_ws(self):
        up = socket.create_connection(("127.0.0.1", UP))
        req = f"{self.command} {self.path} HTTP/1.1\r\n" + "".join(f"{k}: {v}\r\n" for k, v in self.headers.items()) + "\r\n"
        up.sendall(req.replace(f":{LISTEN}", f":{UP}").encode())
        cl = self.connection
        def c2s():
            try:
                while True:
                    d = cl.recv(65536)
                    if not d: break
                    up.sendall(d)
            except Exception: pass
            try: up.close()
            except Exception: pass
        threading.Thread(target=c2s, daemon=True).start()
        buf = b""; head = True
        try:
            while True:
                d = up.recv(65536)
                if not d: break
                cl.sendall(d)
                buf += d
                if head:
                    if b"\r\n\r\n" not in buf: continue
                    buf = buf.split(b"\r\n\r\n", 1)[1]; head = False
                fr, buf = frames(buf)
                for op, p in fr:
                    if op == 1:
                        with LOCK: REC["gateway"].append(p.decode().replace(A.decode(), B.decode()))
                save()
        except Exception: pass
        self.close_connection = True
    def handle_any(self):
        if self.headers.get("Upgrade", "").lower() == "websocket":
            return self.relay_ws()
        n = int(self.headers.get("Content-Length") or 0)
        body = self.rfile.read(n) if n else b""
        s = socket.create_connection(("127.0.0.1", UP))
        hdrs = "".join(f"{k}: {v}\r\n" for k, v in self.headers.items() if k.lower() not in ("host", "connection", "accept-encoding"))
        s.sendall(f"{self.command} {self.path} HTTP/1.1\r\nHost: 127.0.0.1:{UP}\r\nConnection: close\r\n{hdrs}\r\n".encode() + body)
        resp = b""
        while True:
            d = s.recv(65536)
            if not d: break
            resp += d
        s.close()
        head, _, data = resp.partition(b"\r\n\r\n")
        lines = head.split(b"\r\n"); status = int(lines[0].split()[1])
        hh = {}
        for l in lines[1:]:
            k, _, v = l.partition(b":"); hh[k.strip().lower().decode()] = v.strip().decode()
        if hh.get("transfer-encoding", "").lower() == "chunked":
            out = b""; rest = data
            while rest:
                sz, _, rest = rest.partition(b"\r\n"); n = int(sz.split(b";")[0], 16)
                if n == 0: break
                out += rest[:n]; rest = rest[n + 2:]
            data = out
        ct = hh.get("content-type", "application/octet-stream")
        if "json" in ct or "text" in ct:
            data = data.replace(A, B)
        key = f"{self.command} {self.path}"
        with LOCK: REC["http"][key] = {"status": status, "type": ct, "body": base64.b64encode(data).decode(), "req": base64.b64encode(body[:4000]).decode()}
        save()
        self.send_response(status)
        self.send_header("Content-Type", ct)
        self.send_header("Content-Length", str(len(data)))
        for k in ("retry-after",):
            if k in hh: self.send_header(k, hh[k])
        self.end_headers()
        self.wfile.write(data)
    do_GET = do_POST = do_PUT = do_PATCH = do_DELETE = do_HEAD = handle_any

ThreadingHTTPServer(("127.0.0.1", LISTEN), H).serve_forever()
