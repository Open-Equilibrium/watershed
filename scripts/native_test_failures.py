import json
import subprocess
import sys
from pathlib import Path

LONGEST = 2000
LONGEST_RAW = 8000
MOST = 50
MOST_DETAILS = 5
UNKNOWN = (AttributeError, KeyError, TypeError, ValueError)


def cut(text, longest=LONGEST):
    return text if len(text) <= longest else f"{text[:longest]} … ({len(text)} characters)"


def said(*command):
    try:
        done = subprocess.run(command, capture_output=True, text=True, errors="replace", timeout=120)
    except (OSError, subprocess.TimeoutExpired) as error:
        return str(error)
    return (done.stdout if done.returncode == 0 else done.stdout + done.stderr).strip()


def results(bundle, *asked):
    return said("xcrun", "xcresulttool", "get", "test-results", *asked, "--compact", "--path", bundle)


def failures(nodes, test=""):
    for node in nodes:
        if node["nodeType"] == "Test Case":
            test = node["nodeIdentifier"]
        if node["nodeType"] == "Failure Message":
            place = node.get("sourceLocation")
            at = f" {Path(place['filePath']).name}:{place['lineNumber']}" if place else ""
            yield f"{test}{at}: {cut(' '.join(node['name'].split()))}"
        yield from failures(node.get("children", []), test)


def raw(bundle):
    summary = results(bundle, "summary")
    try:
        tests = list(dict.fromkeys(failed["testIdentifierString"] for failed in json.loads(summary)["testFailures"]))
    except UNKNOWN:
        tests = []
    details = [results(bundle, "test-details", "--test-id", test) for test in tests[:MOST_DETAILS]]
    return ["No failed assertion was read from the result, so here is what it holds:", *(cut(text, LONGEST_RAW) for text in [summary, *details])]


def report(bundle):
    try:
        found = list(failures(json.loads(results(bundle, "tests"))["testNodes"]))
    except UNKNOWN:
        found = []
    more = [f"and {len(found) - MOST} more"] if len(found) > MOST else []
    return [*found[:MOST], *more] or raw(bundle)


def machine():
    try:
        cards = json.loads(said("system_profiler", "SPDisplaysDataType", "-json"))["SPDisplaysDataType"]
        metal = ", ".join(f"{card.get('sppci_model')} ({card.get('spdisplays_mtlgpufamilysupport', 'no Metal')})" for card in cards)
    except UNKNOWN:
        metal = "unknown"
    return [f"macOS {said('sw_vers', '-productVersion')} ({said('sw_vers', '-buildVersion')})", f"Graphics: {metal or 'none'}"]


if __name__ == "__main__":
    if Path(sys.argv[1]).exists():
        print("\n".join([*machine(), *report(sys.argv[1])]))
    else:
        print("The app tests left no result: an earlier step failed.")
