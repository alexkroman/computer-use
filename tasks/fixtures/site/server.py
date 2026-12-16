#!/usr/bin/env python3
"""Local site for browser tasks: static pages, a form endpoint that records
what was submitted, a file download, and the 2048 game with its progress report."""

import json
import os
import sys
import urllib.parse
from http.server import SimpleHTTPRequestHandler, ThreadingHTTPServer

HERE = os.path.dirname(os.path.abspath(__file__))
HOME = os.path.expanduser("~")


class Handler(SimpleHTTPRequestHandler):
    def __init__(self, *args, **kwargs):
        super().__init__(*args, directory=HERE, **kwargs)

    def log_message(self, *args):
        pass

    def do_GET(self):
        if self.path.startswith("/files/"):
            name = os.path.basename(self.path)
            path = os.path.join(HERE, "files", name)
            if not os.path.isfile(path):
                return self.send_error(404)
            data = open(path, "rb").read()
            self.send_response(200)
            self.send_header("Content-Type", "application/octet-stream")
            self.send_header("Content-Disposition", f'attachment; filename="{name}"')
            self.send_header("Content-Length", str(len(data)))
            self.end_headers()
            self.wfile.write(data)
            return
        super().do_GET()

    def do_POST(self):
        length = int(self.headers.get("Content-Length", 0))
        fields = urllib.parse.parse_qs(self.rfile.read(length).decode(), keep_blank_values=True)
        record = {k: v[0] if len(v) == 1 else v for k, v in fields.items()}
        record["_form"] = self.path
        if self.path.startswith("/2048/"):  # the game's progress, sent after every move
            with open(os.path.join(HOME, "game.json"), "w") as out:
                json.dump(record, out, sort_keys=True)
            self.send_response(204)
            self.end_headers()
            return
        with open(os.path.join(HOME, "submitted.json"), "w") as out:
            json.dump(record, out, sort_keys=True)
        # Every submission, in order, for tasks that submit more than once.
        with open(os.path.join(HOME, "submissions.jsonl"), "a") as out:
            out.write(json.dumps(record, sort_keys=True) + "\n")
        body = (
            b"<html><body style='font-family:sans-serif;margin:40px'><h1>Thank you</h1><p>Your submission was received.</p></body></html>"
        )
        self.send_response(200)
        self.send_header("Content-Type", "text/html")
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)


if __name__ == "__main__":
    ThreadingHTTPServer(("127.0.0.1", int(sys.argv[1])), Handler).serve_forever()
