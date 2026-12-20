#!/usr/bin/env python3
import json
import re
import sys

DENY = [
    (re.compile(r"\brm\s+(?:-\S+\s+)*(?:/|~|\*|\.)\s*$"),
     "Refusing rm targeting root / home / '*' / '.'."),
    (re.compile(r"\brm\b[^|;&]*\.(?:git|clawpatch)\b"),
     "Refusing to delete a protected path (.git / .clawpatch)."),
    (re.compile(r"(?:^|[\s;&|])>>?\s*\S*\.(?:git|env)\b"),
     "Refusing to redirect/overwrite into a protected path (.git / .env)."),
    (re.compile(r"\b(?:rm|mv|cp|truncate)\b[^|;&]*(?:\.env\b|\.local\b|secret|credential|\.pem\b|\.key\b)"),
     "Refusing to modify a secrets/credentials file."),
    (re.compile(r"\bgit\s+push\b[^|;&]*(?:--force(?!-with-lease)|\s-f\b)"),
     "Refusing git push --force (use --force-with-lease and human review)."),
    (re.compile(r"\b(?:curl|wget)\b[^|]*\|\s*(?:sudo\s+)?(?:ba)?sh\b"),
     "Refusing to pipe network content into a shell (injection/exfiltration risk)."),
]

WARN = [
    (re.compile(r"\bgit\s+reset\s+--hard\b"), "git reset --hard can discard work."),
    (re.compile(r"\bgit\s+clean\s+-[a-z]*f"), "git clean -f deletes untracked files."),
    (re.compile(r"\bchmod\s+-R\b"), "recursive chmod is broad; scope it tightly."),
]


def main() -> int:
    try:
        data = json.load(sys.stdin)
    except Exception:
        return 0

    if not isinstance(data, dict):
        return 0
    tool_input = data.get("tool_input") or {}
    if not isinstance(tool_input, dict):
        return 0
    cmd = tool_input.get("command") or tool_input.get("cmd") or ""
    if not isinstance(cmd, str):
        return 0

    for rx, reason in DENY:
        if rx.search(cmd):
            json.dump(
                {
                    "hookSpecificOutput": {
                        "hookEventName": "PreToolUse",
                        "permissionDecision": "deny",
                        "permissionDecisionReason": "Watershed guard: " + reason,
                    }
                },
                sys.stdout,
            )
            return 0

    for rx, msg in WARN:
        if rx.search(cmd):
            json.dump({"systemMessage": "Watershed guard: " + msg}, sys.stdout)
            return 0

    return 0


if __name__ == "__main__":
    sys.exit(main())
