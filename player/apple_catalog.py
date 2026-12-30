"""Run RIZE's mobile MusicKit metadata reader in a disposable Firefox profile."""
import json
import pathlib
import socket
import shutil
import signal
import subprocess
import sys
import tempfile
import time


def receive(reader):
    size = b""
    while True:
        char = reader.read(1)
        if char == b":":
            break
        if not char.isdigit() or len(size) >= 9:
            raise ValueError("Invalid Firefox response")
        size += char
    return json.loads(reader.read(int(size)))


def catalog(port, country, playlist, script):
    with socket.create_connection(("127.0.0.1", port), 5) as conn:
        conn.settimeout(30)
        reader = conn.makefile("rb")
        receive(reader)

        def call(method, **params):
            data = json.dumps([0, 1, "WebDriver:" + method, params]).encode()
            conn.sendall(str(len(data)).encode() + b":" + data)
            _, _, error, result = receive(reader)
            if error:
                raise RuntimeError(error["message"])
            return result

        call("NewSession", capabilities={"alwaysMatch": {"pageLoadStrategy": "eager"}})
        call("Navigate", url=f"https://embed.music.apple.com/{country}/playlist/playlist/{playlist}")
        for _ in range(140):
            result = call("ExecuteScript", script="return " + script, args=[], sandbox=None)["value"]
            if result and not result.get("loading"):
                if not result.get("tracks"):
                    raise RuntimeError("MusicKit returned no tracks")
                return result["tracks"]
            time.sleep(0.4)
        raise TimeoutError("MusicKit did not finish")


def main():
    if not shutil.which("firefox"):
        sys.exit(2)
    country, playlist = sys.argv[1:]
    script = sys.stdin.read()
    with tempfile.TemporaryDirectory(prefix="rize-apple-") as folder:
        profile = pathlib.Path(folder)
        (profile / "user.js").write_text(
            'user_pref("marionette.port", 0);\n'
            'user_pref("permissions.default.image", 2);\n'
            'user_pref("media.autoplay.default", 5);\n'
            'user_pref("browser.shell.checkDefaultBrowser", false);\n'
        )
        proc = subprocess.Popen(
            ["firefox", "-headless", "-no-remote", "-profile", folder, "-marionette"],
            stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL,
        )
        def expire(*_):
            raise TimeoutError("Apple Music timeout")

        signal.signal(signal.SIGALRM, expire)
        signal.alarm(80)
        try:
            for _ in range(150):
                portfile = profile / "MarionetteActivePort"
                if portfile.exists() and portfile.stat().st_size:
                    return catalog(int(portfile.read_text()), country, playlist, script)
                if proc.poll() is not None:
                    raise RuntimeError("Firefox failed to start")
                time.sleep(0.1)
            raise TimeoutError("Firefox did not start")
        finally:
            signal.alarm(0)
            proc.terminate()
            try:
                proc.wait(timeout=4)
            except subprocess.TimeoutExpired:
                proc.kill()
                proc.wait()


if __name__ == "__main__":
    json.dump(main(), sys.stdout, ensure_ascii=False)
