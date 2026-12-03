"""DeskTiles Model Context Protocol server. Uses stdio and the enabled local app."""

import json
import os
import socket
import sys
from pathlib import Path

PROTOCOLS = ("2025-11-25", "2025-06-18", "2025-03-26", "2024-11-05")
LIMIT = 16384
WIDGET_ID = {"type": "integer", "minimum": 1, "description": "Stable ID from list_widgets"}
FIELDS = {
    "type": {"enum": ["clock", "date", "now-playing", "system"]},
    "timeZone": {"type": ["string", "null"], "description": "IANA zone for clocks and dates"},
    "title": {"type": ["string", "null"], "minLength": 1, "maxLength": 48},
    "visible": {"type": "boolean"},
    "position": {
        "type": ["array", "null"], "minItems": 2, "maxItems": 2,
        "items": {"type": "integer", "minimum": -100000, "maximum": 100000},
        "description": "[x, y] in virtual desktop pixels. Null restores automatic placement.",
    },
}


def tool(name, description, fields, required=(), read_only=False):
    return {
        "name": name,
        "description": description,
        "inputSchema": {
            "type": "object", "properties": fields, "required": list(required),
            "additionalProperties": False,
        },
        "annotations": {
            "readOnlyHint": read_only, "destructiveHint": name == "delete_widget",
            "idempotentHint": name != "create_widget", "openWorldHint": False,
        },
    }


TOOLS = [
    tool("list_widgets", "List all saved DeskTiles widgets and their stable IDs.", {}, read_only=True),
    tool("get_widget", "Read one widget by its stable ID.", {"id": WIDGET_ID}, ("id",), True),
    tool("create_widget", "Add a clock, date, Now Playing, or System Resources widget.", FIELDS, ("type",)),
    tool("update_widget", "Change only the supplied properties of a widget.", {"id": WIDGET_ID, **FIELDS}, ("id",)),
    tool("delete_widget", "Permanently remove one widget from the DeskTiles layout.", {"id": WIDGET_ID}, ("id",)),
]
TOOL_NAMES = {item["name"] for item in TOOLS}


def call_app(name, arguments):
    local = os.environ.get("LOCALAPPDATA")
    if not local:
        raise ValueError("LOCALAPPDATA is unavailable.")
    try:
        session = json.loads((Path(local) / "DeskTiles" / "mcp-session.json").read_text(encoding="utf-8"))
        port, token = session["port"], session["token"]
        if type(port) is not int or not 1 <= port <= 65535 or not isinstance(token, str) or len(token) != 64:
            raise ValueError("Invalid DeskTiles session.")
    except (OSError, ValueError, TypeError, KeyError):
        raise ValueError("Open DeskTiles and enable Settings → AI connection · MCP.") from None
    request = json.dumps({"token": token, "tool": name, "arguments": arguments}).encode("utf-8")
    if len(request) >= LIMIT:
        raise ValueError("The widget request is too large.")
    try:
        with socket.create_connection(("127.0.0.1", port), timeout=5) as stream:
            stream.sendall(request + b"\n")
            with stream.makefile("rb") as incoming:
                response = json.loads(incoming.readline(65536))
    except (OSError, ValueError):
        raise ValueError("DeskTiles did not respond. Check that MCP is enabled and inspect the widget list before retrying a change.") from None
    if "error" in response:
        raise ValueError(response["error"])
    return response["result"]


def error(id_, code, message):
    return {"jsonrpc": "2.0", "id": id_, "error": {"code": code, "message": message}}


def reply(message):
    if not isinstance(message, dict) or message.get("jsonrpc") != "2.0" or not isinstance(message.get("method"), str):
        return error(None, -32600, "Invalid Request")
    if "id" not in message:
        return None
    id_ = message["id"]
    method, params = message["method"], message.get("params", {})
    if not isinstance(params, dict):
        return error(id_, -32602, "Invalid params")
    if method == "initialize":
        protocol = params.get("protocolVersion")
        result = {
            "protocolVersion": protocol if protocol in PROTOCOLS else PROTOCOLS[0],
            "capabilities": {"tools": {}},
            "serverInfo": {"name": "desktiles", "version": "1.0.0-beta.5"},
        }
    elif method == "ping":
        result = {}
    elif method == "tools/list":
        result = {"tools": TOOLS}
    elif method == "tools/call":
        name = params.get("name")
        arguments = params.get("arguments", {})
        if not isinstance(name, str) or name not in TOOL_NAMES or not isinstance(arguments, dict):
            return error(id_, -32602, "Unknown tool or invalid arguments")
        try:
            payload = call_app(name, arguments)
            result = {"content": [{"type": "text", "text": json.dumps(payload)}]}
        except (OSError, ValueError) as exc:
            result = {"isError": True, "content": [{"type": "text", "text": str(exc)}]}
    else:
        return error(id_, -32601, "Method not found")
    return {"jsonrpc": "2.0", "id": id_, "result": result}


def main():
    while line := sys.stdin.buffer.readline(LIMIT + 1):
        if len(line) > LIMIT:
            while line and not line.endswith(b"\n"):
                line = sys.stdin.buffer.readline(LIMIT + 1)
            response = error(None, -32700, "Request exceeded the size limit")
        else:
            try:
                response = reply(json.loads(line))
            except (ValueError, RecursionError):
                response = error(None, -32700, "Parse error")
        if response is not None:
            print(json.dumps(response), flush=True)


if __name__ == "__main__":
    main()
