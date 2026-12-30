"""Exercise the real ffplay input options against interrupted HTTPS silence."""
import http.server
import pathlib
import ssl
import subprocess
import tempfile
import threading
import os
import re

source = pathlib.Path("src/media.rs").read_text()
args = re.findall(r'"([^"]+)"', source.split('Command::new("ffplay")')[1].split("]);")[0])
requests = []

class Handler(http.server.BaseHTTPRequestHandler):
    def do_GET(self):
        start = int(self.headers.get("Range", "bytes=0-").split("=")[1].split("-")[0])
        requests.append(start)
        self.send_response(206)
        self.send_header("Accept-Ranges", "bytes")
        self.send_header("Content-Range", f"bytes {start}-{len(data)-1}/{len(data)}")
        self.send_header("Content-Length", str(len(data)-start))
        self.end_headers()
        self.wfile.write(data[start:96000] if len(requests)==1 else data[start:])

with tempfile.TemporaryDirectory() as tmp:
    cert = tmp + "/cert.pem"
    subprocess.run(["openssl","req","-x509","-newkey","rsa:2048","-nodes","-subj","/CN=localhost","-addext","subjectAltName=IP:127.0.0.1","-keyout",cert,"-out",cert],check=True,stderr=subprocess.DEVNULL)
    data = subprocess.check_output(["ffmpeg","-loglevel","error","-f","lavfi","-i","anullsrc=d=2","-f","wav","-"])
    server = http.server.HTTPServer(("127.0.0.1",0),Handler)
    ctx = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
    ctx.load_cert_chain(cert)
    server.socket = ctx.wrap_socket(server.socket,server_side=True)
    threading.Thread(target=server.serve_forever,daemon=True).start()
    subprocess.run(["ffplay",*args,"-ca_file",cert,"-i",f"https://127.0.0.1:{server.server_port}/test.wav"],env=dict(os.environ,SDL_AUDIODRIVER="dummy"),timeout=10,check=True)
    server.shutdown()
    assert requests[:2] == [0,96000], requests
    print("HTTPS reconnect OK", requests)
