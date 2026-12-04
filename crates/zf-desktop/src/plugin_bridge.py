"""Protocol adapter inside WASI. The Rust broker enforces every host permission."""

import contextlib
import importlib.util
import json
import os
import sys


wire = sys.stdout


def send(message):
    print(json.dumps(message, ensure_ascii=True, allow_nan=False), file=wire, flush=True)


def host(kind, arguments):
    send({"request": {"kind": kind, **arguments}})
    response = json.loads(sys.stdin.readline(262145))
    if "error" in response:
        raise PermissionError(response["error"])
    return response["result"]


class Tools:
    def __init__(self):
        self.registered = {}

    def register(self, definition):
        name = definition["name"]
        if len(self.registered) >= 32 or name in self.registered:
            raise ValueError("invalid number of plugin tools or duplicate name")
        if not callable(definition["exec"]):
            raise TypeError("tool exec must be callable")
        self.registered[name] = definition


class Files:
    def read(self, name):
        return host("read", {"path": name})

    def write(self, name, content):
        return host("write", {"path": name, "content": content})


class Network:
    def fetch(self, url):
        return host("fetch", {"url": url})


class Logger:
    def info(self, _text):
        pass

    error = info


class Context:
    def __init__(self):
        self.tool = Tools()
        self.files = Files()
        self.net = Network()
        self.log = Logger()
        self.config = {}


def main():
    job = json.loads(sys.stdin.readline(262145))
    entry = job["entry"]
    sys.path.insert(0, os.path.dirname(entry))
    module = importlib.util.module_from_spec(
        spec := importlib.util.spec_from_file_location("vesper_guest_plugin", entry)
    )
    spec.loader.exec_module(module)
    ctx = Context()
    module.setup(ctx)
    tools = ctx.tool.registered
    if job["method"] == "list":
        return [
            {"name": name, "description": tool.get("description", tool.get("desc", ""))}
            for name, tool in tools.items()
        ]
    return tools[job["tool"]]["exec"](job["arguments"])


try:
    with contextlib.redirect_stdout(sys.stderr):
        result = main()
    send({"result": result})
except Exception as error:
    send({"error": f"{type(error).__name__}: {str(error)[:512]}"})
