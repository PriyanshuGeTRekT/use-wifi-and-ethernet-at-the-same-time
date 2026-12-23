"""A tiny web server for the tests: one file of random data, with or without byte ranges."""
import hashlib, os, re, sys
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

SIZE = int(sys.argv[2]) if len(sys.argv) > 2 else 60_000_000
DATA = os.urandom(SIZE)


class H(BaseHTTPRequestHandler):
    protocol_version = "HTTP/1.1"

    def log_message(self, *a):
        pass

    def do_GET(self):
        if self.path == "/sha256":
            body, code, extra = hashlib.sha256(DATA).hexdigest().encode(), 200, {}
        elif self.path == "/ip":
            body, code, extra = self.client_address[0].encode(), 200, {}
        else:
            m = re.match(r"bytes=(\d+)-(\d*)", self.headers.get("Range", ""))
            if m and not self.path.startswith("/plain"):
                a, b = int(m[1]), min(int(m[2] or SIZE - 1), SIZE - 1)
                body, code, extra = memoryview(DATA)[a : b + 1], 206, {"Content-Range": f"bytes {a}-{b}/{SIZE}", "ETag": '"1"'}
            else:
                body, code, extra = DATA, 200, {}
        self.send_response(code)
        for k, v in {**extra, "Content-Length": len(body), "Content-Type": "application/octet-stream"}.items():
            self.send_header(k, str(v))
        self.end_headers()
        try:
            for i in range(0, len(body), 65536):
                self.wfile.write(body[i : i + 65536])
        except OSError:
            pass


ThreadingHTTPServer.daemon_threads = True
ThreadingHTTPServer(("0.0.0.0", int(sys.argv[1])), H).serve_forever()
