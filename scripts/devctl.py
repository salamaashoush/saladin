#!/usr/bin/env python3
"""The line to a running game: one JSON request a line, one answer a line.

    python3 scripts/devctl.py 7777 '{"query": "tick"}' '{"step": 200}'

The other scripts are built on `Line`. README.md lists what may be asked.
"""

from __future__ import annotations

import json
import socket
import subprocess
import sys
import time


class Refused(RuntimeError):
    """The game would not do as asked."""


class Line:
    def __init__(self, port: int, process: subprocess.Popen | None = None, seconds: float = 30.0) -> None:
        """Waits for the game to listen, or for the process behind it to end."""
        end = time.time() + seconds
        while True:
            try:
                self.file = socket.create_connection(("127.0.0.1", port), timeout=300).makefile("rw")
                return
            except OSError as why:
                if (process and process.poll() is not None) or time.time() > end:
                    raise Refused(f"nothing answers on port {port}") from why
                time.sleep(0.1)

    def ask(self, **request) -> dict:
        try:
            self.file.write(json.dumps(request) + "\n")
            self.file.flush()
            line = self.file.readline()
        except OSError as why:
            raise Refused(f"the game is gone: {why}") from why
        if not line:
            raise Refused("the game is gone")
        answer = json.loads(line)
        if not answer.get("ok", True):
            raise Refused(f"{request}: {answer}")
        return answer

    def query(self, query: str, **request) -> dict:
        return self.ask(query=query, **request)


def stop(process: subprocess.Popen) -> None:
    process.terminate()
    try:
        process.wait(10)
    except subprocess.TimeoutExpired:
        process.kill()
        process.wait()


def main(args: list[str]) -> int:
    if not args or args[0] in ("-h", "--help"):
        print(__doc__)
        return 0
    try:
        line = Line(int(args[0]), seconds=2)
        for request in args[1:] or ['{"query": "tick"}']:
            print(json.dumps(line.ask(**json.loads(request))))
    except Refused as why:
        print(why, file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
