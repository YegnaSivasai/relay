"""Check tracked text for invalid UTF-8 and common double-encoding errors."""

import re
import subprocess
import sys
from pathlib import Path


# UTF-8 continuation bytes can appear as Latin-1 or Windows-1252 characters
# when a file is opened with the wrong encoding and saved again.
continuations = bytes(range(0x80, 0xC0))
characters = continuations.decode("latin1") + continuations.decode("cp1252", "ignore")
tail = f"[{re.escape(characters)}]"
garbled = re.compile(
    rf"[\xc2-\xdf]{tail}|[\xe0-\xef]{tail}{{2}}|[\xf0-\xf4]{tail}{{3}}"
    r"|[\x80-\x9f]"
)


def check(path):
    data = path.read_bytes()
    try:
        source = data.decode("utf-8")
    except UnicodeDecodeError as error:
        line = data.count(b"\n", 0, error.start) + 1
        print(f"{path}:{line}: invalid UTF-8 ({error.reason})")
        return False

    valid = True
    for number, line in enumerate(source.split("\n"), 1):
        match = garbled.search(line)
        if match:
            print(f"{path}:{number}:{match.start() + 1}: possible garbled text {ascii(match[0])}")
            valid = False
    return valid


def main():
    files = subprocess.check_output(["git", "ls-files", "-z"]).decode("utf-8")
    failures = 0
    for name in files.rstrip("\0").split("\0"):
        path = Path(name)
        if path.suffix.lower() in {".ttf", ".deflate", ".ico", ".png"}:
            continue
        if not check(path):
            failures += 1
    return int(failures > 0)


if __name__ == "__main__":
    sys.exit(main())
