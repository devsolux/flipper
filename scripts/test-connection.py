#!/usr/bin/env python3
"""Authenticated, read-only MCP smoke check. Never invokes a device tool."""

import argparse
import json
import os
import sys
import urllib.error
import urllib.parse
import urllib.request
from http.client import HTTPMessage
from typing import IO, Any

PROTOCOL_VERSION = "2026-07-28"
META = "io.modelcontextprotocol/"


class NoRedirect(urllib.request.HTTPRedirectHandler):
    def redirect_request(
        self,
        req: urllib.request.Request,
        fp: IO[bytes],
        code: int,
        msg: str,
        headers: HTTPMessage,
        newurl: str,
    ) -> None:
        return None  # Never forward an Authorization token to another endpoint.


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("url", help="Exact /mcp URL; use HTTPS for a remote relay")
    parser.add_argument(
        "--allow-local-http",
        action="store_true",
        help="Explicitly accept plaintext only on an isolated, trusted LAN",
    )
    args = parser.parse_args()
    url = urllib.parse.urlsplit(args.url)
    if (
        not url.hostname
        or url.path != "/mcp"
        or url.query
        or url.fragment
        or url.username
        or url.password
    ):
        parser.error("Provide a credential-free URL ending exactly in /mcp")
    if url.scheme != "https" and not (url.scheme == "http" and args.allow_local_http):
        parser.error("HTTPS is required unless --allow-local-http is explicitly set")
    token = os.environ.get("FLIPPER_MCP_TOKEN", "")
    if len(token) != 64 or any(c not in "0123456789abcdefABCDEF" for c in token):
        parser.error("Set FLIPPER_MCP_TOKEN to the provisioned 64-character hexadecimal token")
    opener = urllib.request.build_opener(urllib.request.ProxyHandler({}), NoRedirect())

    def request(method: str, identifier: int) -> Any:
        meta = {
            f"{META}protocolVersion": PROTOCOL_VERSION,
            f"{META}clientInfo": {"name": "flipper-mcp-smoke-test", "version": "1.0.1"},
            f"{META}clientCapabilities": {},
        }
        payload = json.dumps(
            {"jsonrpc": "2.0", "id": identifier, "method": method, "params": {"_meta": meta}}
        ).encode()
        req = urllib.request.Request(
            args.url,
            data=payload,
            method="POST",
            headers={
                "Authorization": f"Bearer {token}",
                "Content-Type": "application/json",
                "Accept": "application/json, text/event-stream",
                "MCP-Protocol-Version": PROTOCOL_VERSION,
                "Mcp-Method": method,
            },
        )
        with opener.open(req, timeout=50) as response:
            body = response.read(65537)
        if len(body) > 65536:
            raise ValueError("Response exceeds 64 KiB")
        result = json.loads(body)
        if result.get("jsonrpc") != "2.0" or result.get("id") != identifier or "error" in result:
            raise ValueError("Unexpected or failed MCP response")
        if result["result"].get("resultType") != "complete":
            raise ValueError("Incomplete MCP result")
        return result["result"]

    server = request("server/discover", 1)
    if PROTOCOL_VERSION not in server["supportedVersions"]:
        raise ValueError("Unsupported server protocol version")
    tools = request("tools/list", 2)["tools"]
    summary = {
        "serverInfo": server["_meta"][f"{META}serverInfo"],
        "supportedVersions": server["supportedVersions"],
        "tools": [tool["name"] for tool in tools],
    }
    print(json.dumps(summary, indent=2))
    print("Read-only protocol check passed. No tools were executed.")


if __name__ == "__main__":
    try:
        main()
    except (OSError, ValueError, KeyError, urllib.error.URLError) as error:
        print(f"Connection check failed: {type(error).__name__}", file=sys.stderr)
        sys.exit(1)
