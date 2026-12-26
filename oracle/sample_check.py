#!/usr/bin/env python3
"""Runs the original Kotlin parsers and the Rust ports on the same sample pages and compares
their results and the requests they send. No website is contacted.

    python oracle/sample_check.py [SOURCE ...] [--verbose]

Needs a debug build of the CLI (cargo build -p rustatsu-cli) and of the harness
((cd oracle && ./gradlew installDist)). The pages are in samples.py. They were written from the
Kotlin code, so they show that a port reads a page like the original does, not that the website
still looks like that.
"""

import argparse
import concurrent.futures
import datetime
import http.server
import json
import os
import pathlib
import re
import subprocess
import sys
import tempfile
import threading
import time
import urllib.parse

import samples
import png

ROOT = pathlib.Path(__file__).resolve().parent.parent
LIB = ROOT / "oracle/build/install/rustatsu-oracle/lib"
RUST = ROOT / "target/debug" / ("rustatsu.exe" if os.name == "nt" else "rustatsu")
# `Set` fields of the Kotlin model, see oracle-diff.
SETS = {"altTitles", "tags", "authors", "availableTags", "availableStates", "availableContentRating",
        "availableContentTypes", "availableDemographics", "availableLocales"}
HEADERS = ("User-Agent", "Referer", "X-Requested-With", "X-CSRF-TOKEN", "Content-Type")


class Site(http.server.ThreadingHTTPServer):
    """Plays every website. The path is the number of the case, X-Test-Url the real address."""

    daemon_threads = True

    def __init__(self, cases):
        super().__init__(("127.0.0.1", 0), Handler)
        self.cases = cases
        self.requests = {}
        self.lock = threading.Lock()

    def handle_error(self, request, client_address):
        if not isinstance(sys.exception(), ConnectionError):  # A finished client hangs up.
            super().handle_error(request, client_address)


class Handler(http.server.BaseHTTPRequestHandler):
    protocol_version = "HTTP/1.1"

    def answer(self):
        url = self.headers.get("X-Test-Url", "")
        body = self.rfile.read(int(self.headers.get("Content-Length") or 0)).decode()
        case = int(self.path.strip("/"))
        # The two sides escape some characters differently; the site reads the same address.
        plain = urllib.parse.unquote(url)
        with self.server.lock:
            self.server.requests.setdefault(case, []).append({
                "request": f"{self.command} {plain}", "body": form(body),
                **{h: v for h in HEADERS if (v := self.headers.get(h))}})
        for pattern, reply in self.server.cases[case]["routes"]:
            if re.search(pattern, f"{self.command} {plain}"):
                break
        else:
            reply = 404
        status, text = (reply, "") if isinstance(reply, int) else (200, reply)
        data = text if isinstance(text, bytes) else text.encode()
        self.send_response(status)
        self.send_header("Content-Type", content_type(text))
        self.send_header("Content-Length", str(len(data)))
        self.end_headers()
        if self.command != "HEAD":
            self.wfile.write(data)

    do_GET = do_POST = do_HEAD = answer

    def log_message(self, *_):
        pass


def content_type(text):
    if isinstance(text, bytes):
        return "image/png"
    return "application/json" if text[:1] in ("{", "[") else "text/html; charset=utf-8"


def form(body):
    """The fields of a form in a fixed order; upstream takes them from a hash map."""
    return sorted(urllib.parse.unquote_plus(pair) for pair in body.split("&")) if body else []


def arguments(case, side, index, directory):
    """`OUT` in a sample stands for the file an image is saved to."""
    return [str(directory / f"{side}-{index}.png") if a == "OUT" else a for a in case["args"]]


def run_kotlin(cases, base, directory):
    """All cases in one JVM, which takes most of the time to start."""
    file = directory / "batch.txt"
    file.write_text("\n".join("\t".join(arguments(c, "kotlin", i, directory)) for i, c in enumerate(cases)), encoding="utf-8")
    out = subprocess.run(
        ["java", "-Duser.timezone=UTC", "-Dfile.encoding=UTF-8", "-Dstdout.encoding=UTF-8", "-cp",
         f"{LIB}/*", "org.rustatsu.oracle.OracleKt", "batch", str(file)],
        env={**os.environ, "ORACLE_TEST_SITE": base}, capture_output=True, encoding="utf-8")
    results = [json.loads(line) for line in out.stdout.splitlines() if line.startswith("{")]
    if len(results) != len(cases):
        sys.exit(f"the Kotlin side stopped after {len(results)} of {len(cases)} cases:\n{out.stderr[-3000:]}")
    return results


def run_rust(index, case, base, directory):
    out = subprocess.run([RUST, "--json", *arguments(case, "rust", index, directory)], env={**os.environ, "RUSTATSU_TEST_SITE": f"{base}/{index}"},
                         capture_output=True, encoding="utf-8", timeout=60)
    if out.returncode:
        return {"error": out.stderr.strip()[-300:]}
    return {"output": json.loads(out.stdout)}


def days_ago(millis, zone):
    """For "today" and "yesterday", which mean midnight: Kotlin runs in UTC, because the ports read
    written dates as UTC, but these words are about the user's own day."""
    then = datetime.datetime.fromtimestamp(millis / 1000, zone)
    if then.time() != datetime.time():
        return millis  # Not midnight, so not such a word.
    return (datetime.datetime.now(zone).date() - then.date()).days


def compare(path, kotlin, rust, out):
    key = path.rsplit(".", 1)[-1]
    if key in ("coverUrl", "description") and not kotlin and not rust:
        return  # The ports store "nothing" where upstream sometimes stores an empty text.
    if key == "authors":
        kotlin = [a for a in kotlin if a]
    if key == "sortOrders":  # The app sorts them; only the first one, the default, counts.
        kotlin, rust = ([v[0], *sorted(v[1:])] for v in (kotlin, rust))
    if isinstance(kotlin, dict) and isinstance(rust, dict):
        for name in {**kotlin, **rust}:
            compare(f"{path}.{name}", kotlin.get(name, "(absent)"), rust.get(name, "(absent)"), out)
    elif isinstance(kotlin, list) and isinstance(rust, list):
        if key in SETS:
            # Lists as well: a port must not show an entry twice where a set holds it once.
            kotlin, rust = (sorted(v, key=lambda x: json.dumps(x, sort_keys=True)) for v in (kotlin, rust))
        if len(kotlin) != len(rust):
            out.append(f"{path}: {len(kotlin)} entries in Kotlin, {len(rust)} in Rust")
        for i, (k, r) in enumerate(zip(kotlin, rust)):
            compare(f"{path}[{i}]", k, r, out)
    elif key == "uploadDate" and abs(kotlin - time.time() * 1000) < 2 * 366 * 86_400_000:
        # "2 hours ago" is counted from now, and the two sides do not run at the same moment.
        if abs(kotlin - rust) > 60_000 and days_ago(kotlin, datetime.UTC) != days_ago(rust, None):
            out.append(f"{path}: {kotlin} (Kotlin), {rust} (Rust), {(rust - kotlin) / 3_600_000:+.2f} hours")
    elif key == "uploadDate" and abs(kotlin - rust) < 1000:
        pass  # A date without fractions of a second carries those of the clock in some originals.
    elif isinstance(kotlin, float) or isinstance(rust, float):
        if not isinstance(kotlin, (int, float)) or not isinstance(rust, (int, float)) or abs(kotlin - rust) > 1e-5:
            out.append(f"{path}: {kotlin!r} (Kotlin), {rust!r} (Rust)")
    elif kotlin != rust:
        out.append(f"{path}: {kotlin!r} (Kotlin), {rust!r} (Rust)")


def compare_images(directory, index, out):
    """The port stores JPEG, so the values differ a little everywhere; a misplaced part differs a lot."""
    (kw, kh, kotlin), (rw, rh, rust) = (png.read(directory / f"{side}-{index}.png") for side in ("kotlin", "rust"))
    if (kw, kh) != (rw, rh):
        out.append(f"$image: {kw}x{kh} in Kotlin, {rw}x{rh} in Rust")
        return
    gaps = [abs(a - b) for a, b in zip(kotlin, rust)]
    average, worst = sum(gaps) / len(gaps), max(gaps)
    if average > 1 or worst > 24:
        out.append(f"$image: values differ by {average:.2f} on average, {worst} at most")


def check(case, index, directory, kotlin, rust, kotlin_requests, rust_requests):
    """Differences of one case, without those the port makes on purpose."""
    found = []
    if case["args"][0] == "image" and "output" in kotlin and "output" in rust:
        compare_images(directory, index, found)
    if ("error" in kotlin) != ("error" in rust):
        found.append(f"$result: {json.dumps(kotlin, ensure_ascii=False)[:300]} (Kotlin), "
                     f"{json.dumps(rust, ensure_ascii=False)[:300]} (Rust)")
    elif "output" in kotlin:
        compare("$", kotlin["output"], rust["output"], found)
    # Both sides load some pages at the same time, so the order means nothing.
    order = lambda r: (r["request"], r["body"])
    compare("$requests", sorted(kotlin_requests, key=order), sorted(rust_requests, key=order), found)
    unexpected, used = [], set()
    for line in found:
        reason = next((r for r in case["known"] if re.search(r, line)), None)
        used.add(reason) if reason else unexpected.append(line)
    # A deviation that no longer shows up is a mistake in the port or in the list.
    unexpected += [f"expected difference is gone: {r}" for r in case["known"] if r not in used]
    return unexpected


def main():
    args = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    args.add_argument("source", nargs="*", type=str.upper)
    args.add_argument("--verbose", action="store_true", help="also print the results")
    args = args.parse_args()
    cases = [c for c in samples.CASES if not args.source or c["args"][1] in args.source]
    if not cases:
        sys.exit("no samples for " + ", ".join(args.source))
    for needed in (LIB, RUST):
        if not needed.exists():
            sys.exit(f"{needed} is missing, see the top of this file")

    sites = [Site(cases), Site(cases)]
    for site in sites:
        threading.Thread(target=site.serve_forever, daemon=True).start()
    kotlin_base, rust_base = (f"http://127.0.0.1:{s.server_port}" for s in sites)
    with tempfile.TemporaryDirectory() as directory:
        directory = pathlib.Path(directory)
        with concurrent.futures.ThreadPoolExecutor(5) as pool:
            kotlin = pool.submit(run_kotlin, cases, kotlin_base, directory)
            rust = [pool.submit(run_rust, i, c, rust_base, directory) for i, c in enumerate(cases)]
            kotlin, rust = kotlin.result(), [r.result() for r in rust]
        return report(args, cases, sites, directory, kotlin, rust)


def report(args, cases, sites, directory, kotlin, rust):
    failed = 0
    for i, case in enumerate(cases):
        requests = [s.requests.get(i, []) for s in sites]
        lines = check(case, i, directory, kotlin[i], rust[i], *requests)
        failed += bool(lines)
        both_fail = "error" in kotlin[i] and "error" in rust[i]
        note = " (both refuse)" if both_fail else ""
        if both_fail and not case["fails"]:
            lines.append(f"both sides failed, the sample is wrong: {kotlin[i]['error']} / {rust[i]['error']}")
            failed += len(lines) == 1
        print(f"{'DIFF' if lines else 'ok  '} {' '.join(a if len(a) < 200 else a[:200] + '...' for a in case['args'])}{note}")
        for line in lines[:25]:
            print("       " + line)
        if args.verbose:
            print(json.dumps([kotlin[i], requests[0]], ensure_ascii=False, indent=1))
    print(f"\n{len(cases)} cases, {len({c['args'][1] for c in cases})} sources, {failed} with differences")
    return bool(failed)


if __name__ == "__main__":
    sys.stdout.reconfigure(encoding="utf-8")
    sys.exit(main())
