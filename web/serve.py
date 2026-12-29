"""Preview one generated ICE-Wing static site on loopback. No game traffic."""
from argparse import ArgumentParser
from functools import partial
from http.server import SimpleHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path
import webbrowser


class StaticSite(SimpleHTTPRequestHandler):
    def list_directory(self, path):
        return self.send_error(404)

    def send_head(self):
        if self.headers.get("Host", "") not in self.server.hosts:
            self.send_error(400)
            return
        if self.path.partition("?")[0] == "/bugs":
            self.path = "/bugs.html"
        target = Path(self.translate_path(self.path)).resolve()
        if not target.is_relative_to(Path(self.directory).resolve()):
            self.send_error(404)
            return
        return super().send_head()

    def end_headers(self):
        self.send_header("X-Content-Type-Options", "nosniff")
        self.send_header("Referrer-Policy", "no-referrer")
        self.send_header("X-Frame-Options", "DENY")
        self.send_header("Cache-Control", "no-cache" if self.path.partition("?")[0].endswith(("/", ".html"))
                         else "private, max-age=3600")
        super().end_headers()

    def guess_type(self, path):
        if path.endswith(".js"):
            return "text/javascript"
        return super().guess_type(path)


class Preview(ThreadingHTTPServer):
    request_queue_size = 100

    def __init__(self, path, port):
        root = Path(path).resolve()
        if not (root / ".icewing-static").is_file() or not (root / "index.html").is_file():
            raise ValueError(f"No generated ICE-Wing site under {root}")
        super().__init__(("127.0.0.1", port), partial(StaticSite, directory=str(root)))
        self.hosts = {f"127.0.0.1:{self.server_port}", f"localhost:{self.server_port}"}
        self.url = f"http://127.0.0.1:{self.server_port}/"


if __name__ == "__main__":
    parser = ArgumentParser(description=__doc__)
    parser.add_argument("--site", default=Path(__file__).resolve().parents[1] / "dist/web")
    parser.add_argument("--port", type=int, default=8765)
    parser.add_argument("--open", action="store_true", help="Open the game in the browser automatically")
    args = parser.parse_args()
    with Preview(args.site, args.port) as http:
        print(f"ICE-Wing at {http.url}  |  Play at {http.url}play/  |  Ctrl+C to stop", flush=True)
        if args.open:
            webbrowser.open(http.url + "play/")
        try:
            http.serve_forever()
        except KeyboardInterrupt:
            pass
