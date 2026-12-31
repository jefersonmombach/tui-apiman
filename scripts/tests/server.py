"""The local server of the installer tests. It replaces the release addresses of GitHub.

usage: python3 server.py <directory> <state-directory> [address]

It writes its port to <state-directory>/port and one line for each request to
<state-directory>/requests. A path that starts with a word below changes the answer for a
package. The rest of the path is then the normal path.

  /slow/       sends one part of the package, and then waits
  /truncated/  closes the connection before the end of the package
"""

import functools
import http.server
import os
import socketserver
import sys
import time


class Handler(http.server.SimpleHTTPRequestHandler):
    def do_GET(self):
        with open(os.path.join(STATE, "requests"), "a", encoding="ascii") as log:
            log.write(ascii(self.path) + "\n")
        mode, _, rest = self.path.lstrip("/").partition("/")
        if mode not in ("slow", "truncated"):
            super().do_GET()
            return
        self.path = "/" + rest
        if not os.path.basename(rest).startswith("apiman-"):
            super().do_GET()
            return
        with open(self.translate_path(self.path), "rb") as package:
            data = package.read()
        self.send_response(200)
        self.send_header("Content-Length", str(len(data)))
        self.end_headers()
        self.wfile.write(data[: len(data) // 2])
        self.wfile.flush()
        if mode == "slow":
            time.sleep(20)
        self.close_connection = True

    def log_message(self, *arguments):
        pass


class Server(http.server.ThreadingHTTPServer):
    daemon_threads = True

    def server_bind(self):
        # The normal method asks DNS for the name of the address, and this can take many seconds.
        socketserver.TCPServer.server_bind(self)
        self.server_name, self.server_port = self.server_address[:2]

    def handle_error(self, request, client_address):
        # A test stops the installer during a download.
        pass


ROOT, STATE = sys.argv[1], sys.argv[2]
ADDRESS = sys.argv[3] if len(sys.argv) > 3 else "127.0.0.1"
with Server((ADDRESS, 0), functools.partial(Handler, directory=ROOT)) as server:
    temporary = os.path.join(STATE, "port.new")
    with open(temporary, "w", encoding="ascii") as port:
        port.write(str(server.server_address[1]) + "\n")
    os.replace(temporary, os.path.join(STATE, "port"))
    server.serve_forever()
