#!/usr/bin/env python3
"""Generate a local 256-bit bearer token. Do not paste it into tracked files."""

import secrets

print(secrets.token_hex(32))
