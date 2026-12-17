# SPDX-License-Identifier: Apache-2.0
# Copyright 2026 The Matia Authors
"""One trusted CPython hook. Wire stdout is separate from plugin print()."""
import json
import sys

wire_in, wire_out = sys.stdin.buffer, sys.stdout.buffer
sys.stdout = sys.stderr


def send(frame):
    wire_out.write(json.dumps(frame, separators=(",", ":")).encode("ascii") + b"\n")
    wire_out.flush()


class Doc:
    def __init__(self):
        self._id = 0

    def _call(self, method, **params):
        self._id += 1
        send({"jsonrpc": "2.0", "id": self._id, "method": method, "params": params})
        response = json.loads(wire_in.readline())
        if response["id"] != self._id or response["jsonrpc"] != "2.0":
            raise RuntimeError("invalid host response")
        return response["result"]

    def root(self):
        return self._call("doc.root")

    def get(self, node_id):
        return self._call("doc.get", id=node_id)

    def select(self, kind, *, limit):
        """Return up to limit matching nodes in document order."""
        return self._call("doc.select", kind=kind, limit=limit)

    def update(self, node_id, text):
        return self._call("doc.update", id=node_id, text=text)


try:
    if sys.implementation.name != "cpython":
        raise RuntimeError("CPython required")
    req = json.loads(wire_in.readline())
    if req["jsonrpc"] != "2.0" or req["id"] != 0 or req["method"] != "hook.call":
        raise RuntimeError("invalid hook request")
    params = req["params"]
    module = {"__name__": params["module"]}
    exec(compile(params["source"], "<matia-plugin>", "exec"), module)
    if module[params["function"]](Doc()) is not None:
        raise TypeError("hooks return None; the host computes the patch")
    send({"jsonrpc": "2.0", "id": 0, "result": None})
except BaseException:
    # Never echo exception strings or traceback: these may contain document text.
    send({"jsonrpc": "2.0", "id": 0, "error": {"code": -32005, "message": "hook failed"}})
    sys.exit(1)
