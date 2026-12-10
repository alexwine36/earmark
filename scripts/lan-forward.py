"""TCP forwarder: 127.0.0.1:PORT to TARGET (a URL or host:port). Stdlib only.

Works around macOS Local Network privacy blocking a freshly built server binary: the
server talks to localhost, and this forwards to the LAN. `bun run dev` uses it by default
on macOS (CHAPTARR_FORWARD=0 turns it off).

    python3 scripts/lan-forward.py 18789 http://192.168.1.10:8789
"""

import socket
import sys
import threading
from urllib.parse import urlsplit


def pipe(a, b):
    try:
        while d := a.recv(65536):
            b.sendall(d)
    except OSError:
        pass
    finally:
        a.close()
        b.close()


def main():
    port, target = int(sys.argv[1]), sys.argv[2]
    t = urlsplit(target if "//" in target else f"//{target}")
    upstream = (t.hostname, t.port or 80)
    srv = socket.create_server(("127.0.0.1", port))
    print(f"lan-forward: 127.0.0.1:{port} -> {upstream[0]}:{upstream[1]}", flush=True)
    while True:
        c, _ = srv.accept()
        try:
            u = socket.create_connection(upstream, timeout=10)
        except OSError as e:
            hint = (
                " (macOS Local Network privacy: allow Python and the app that ran"
                " `bun run dev` under System Settings › Privacy & Security › Local Network)"
                if e.errno == 65
                else ""
            )
            print(f"lan-forward: {e}{hint}", file=sys.stderr, flush=True)
            c.close()
            continue
        u.settimeout(None)
        threading.Thread(target=pipe, args=(c, u), daemon=True).start()
        threading.Thread(target=pipe, args=(u, c), daemon=True).start()


if __name__ == "__main__":
    try:
        main()
    except KeyboardInterrupt:
        pass
