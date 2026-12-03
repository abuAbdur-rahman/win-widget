"""Read-only DeskTiles MCP server using the local client's stdio transport."""

import json
import os
from pathlib import Path
import sys

PROTOCOLS = ("2025-11-25", "2025-06-18", "2025-03-26", "2024-11-05")
ZONES = (
    "Africa/Lagos",
    "America/Toronto",
    "Europe/London",
    "America/New_York",
    "America/Los_Angeles",
    "Europe/Paris",
    "Africa/Johannesburg",
    "Asia/Dubai",
    "Asia/Kolkata",
    "Asia/Singapore",
    "Asia/Tokyo",
    "Australia/Sydney",
)
TOOL = {
    "name": "list_widgets",
    "description": "List configured DeskTiles widgets and saved visibility.",
    "inputSchema": {"type": "object", "properties": {}, "additionalProperties": False},
    "annotations": {"readOnlyHint": True, "openWorldHint": False},
}


def read_text(root, name):
    try:
        return (root / name).read_text(encoding="utf-8").splitlines()
    except FileNotFoundError:
        return []


def widgets():
    local = os.environ.get("LOCALAPPDATA")
    if not local:
        raise ValueError("LOCALAPPDATA is unavailable.")
    root = Path(local) / "DeskTiles"
    zones = read_text(root, "time-zones")
    builtin = [
        ("clock", zones[0] if len(zones) > 0 and zones[0] in ZONES else "Africa/Lagos"),
        ("clock", zones[1] if len(zones) > 1 and zones[1] in ZONES else "America/Toronto"),
        ("date", "Africa/Lagos"),
        ("now-playing", None),
        ("system", None),
    ]
    try:
        data = (root / "visibility").read_bytes()
    except FileNotFoundError:
        data = b""
    mask = data[0] if len(data) == 1 else 0b10111
    extra = read_text(root, "extra-widgets")[:3]
    config = [(index + 1, kind, zone) for index, (kind, zone) in enumerate(builtin)]
    for offset, value in enumerate(extra):
        slot = len(builtin) + offset + 1
        if value == "system":
            config.append((slot, "system", None))
        elif value in ZONES:
            config.append((slot, "clock", value))
    return [
        {"slot": slot, "type": kind, "timeZone": zone, "visible": bool(mask & (1 << (slot - 1)))}
        for slot, kind, zone in config
    ]


def reply(message):
    if not isinstance(message, dict) or message.get("jsonrpc") != "2.0":
        return {"jsonrpc": "2.0", "id": None, "error": {"code": -32600, "message": "Invalid Request"}}
    if "id" not in message:
        return None
    response = {"jsonrpc": "2.0", "id": message["id"]}
    method = message.get("method")
    params = message.get("params", {})
    if not isinstance(params, dict):
        response["error"] = {"code": -32602, "message": "Invalid params"}
    elif method == "initialize":
        protocol = params.get("protocolVersion")
        response["result"] = {
            "protocolVersion": protocol if protocol in PROTOCOLS else PROTOCOLS[0],
            "capabilities": {"tools": {}},
            "serverInfo": {"name": "desktiles", "version": "0.1.0"},
        }
    elif method == "ping":
        response["result"] = {}
    elif method == "tools/list":
        response["result"] = {"tools": [TOOL]}
    elif method == "tools/call" and params.get("name") == TOOL["name"]:
        try:
            data = json.dumps({"widgets": widgets()})
            response["result"] = {"content": [{"type": "text", "text": data}]}
        except (OSError, ValueError) as error:
            response["result"] = {
                "content": [{"type": "text", "text": str(error)}],
                "isError": True,
            }
    elif method == "tools/call":
        response["error"] = {"code": -32602, "message": "Unknown tool"}
    else:
        response["error"] = {"code": -32601, "message": "Method not found"}
    return response


def main():
    for line in sys.stdin.buffer:
        try:
            response = reply(json.loads(line))
        except (ValueError, RecursionError):
            response = {"jsonrpc": "2.0", "id": None, "error": {"code": -32700, "message": "Parse error"}}
        if response is not None:
            print(json.dumps(response), flush=True)


if __name__ == "__main__":
    main()
