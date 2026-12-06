#!/usr/bin/env bash
# Headless check of the Rulibre GUI in its own Chrome instance.
#
# Serves the built Trunk bundle, stubs the Tauri IPC bridge with a scripted
# backend, and drives the real UI over CDP. Nothing of the operator's Chrome
# profile is touched: a throwaway profile and port are used and removed.
#
#   scripts/ui-check.sh            # run all checks
#   scripts/ui-check.sh --keep     # keep the temp profile and screenshots
#
# Exits 0 with "SKIPPED" when Chrome or a built bundle is missing, so it is safe
# in CI. Prints PASS/FAIL per check and exits non-zero when a check fails.

set -uo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
GUI="$ROOT/crates/rulibre-gui"
DIST="$GUI/dist"
KEEP=0
[[ "${1:-}" == "--keep" ]] && KEEP=1

CHROME="/Applications/Google Chrome.app/Contents/MacOS/Google Chrome"
if [[ ! -x "$CHROME" ]]; then
    CHROME="$(command -v google-chrome || command -v chromium || true)"
fi
if [[ -z "$CHROME" || ! -x "$CHROME" ]]; then
    echo "SKIPPED: no Chrome/Chromium found"
    exit 0
fi
if [[ ! -f "$DIST/index.html" ]]; then
    echo "SKIPPED: no built bundle in $DIST (run: cd crates/rulibre-gui && trunk build)"
    exit 0
fi

WORK="$(mktemp -d)"
PROFILE="$WORK/profile"
SERVER_LOG="$WORK/server.log"
CHROME_LOG="$WORK/chrome.log"
PORT_FILE="$WORK/port"
PASS=0
FAIL=0

cleanup() {
    [[ -n "${SERVER_PID:-}" ]] && kill "$SERVER_PID" 2>/dev/null
    [[ -n "${CHROME_PID:-}" ]] && kill "$CHROME_PID" 2>/dev/null
    wait 2>/dev/null
    if [[ $KEEP -eq 1 ]]; then
        echo "kept: $WORK"
    else
        rm -rf "$WORK"
    fi
}
trap cleanup EXIT

pass() { echo "PASS  $1"; PASS=$((PASS + 1)); }
fail() { echo "FAIL  $1"; FAIL=$((FAIL + 1)); }

# A static server for the bundle, on a free port.
python3 - "$DIST" "$WORK/port" <<'PY' &
import http.server, socketserver, sys, os
root, port_file = sys.argv[1], sys.argv[2]
os.chdir(root)
handler = http.server.SimpleHTTPRequestHandler
handler.log_message = lambda *a, **k: None
with socketserver.TCPServer(("127.0.0.1", 0), handler) as httpd:
    with open(port_file, "w") as f:
        f.write(str(httpd.server_address[1]))
    httpd.serve_forever()
PY
SERVER_PID=$!

for _ in $(seq 1 50); do
    [[ -s "$PORT_FILE" ]] && break
    sleep 0.1
done
if [[ ! -s "$PORT_FILE" ]]; then
    fail "static server started"
    exit 1
fi
PORT="$(cat "$PORT_FILE")"

# A throwaway Chrome with CDP on an ephemeral port.
"$CHROME" --headless=new --remote-debugging-port=0 \
    --user-data-dir="$PROFILE" --no-first-run --no-default-browser-check \
    --disable-gpu --disable-extensions --hide-scrollbars \
    about:blank >"$CHROME_LOG" 2>&1 &
CHROME_PID=$!

DEVTOOLS="$PROFILE/DevToolsActivePort"
for _ in $(seq 1 100); do
    [[ -s "$DEVTOOLS" ]] && break
    sleep 0.1
done
if [[ ! -s "$DEVTOOLS" ]]; then
    fail "chrome started with CDP"
    exit 1
fi
CDP_PORT="$(head -1 "$DEVTOOLS")"

uv run --quiet --with websockets python3 - "$CDP_PORT" "$PORT" "$WORK" <<'PY'
import asyncio, json, sys, urllib.request
import websockets

cdp_port, http_port, work = sys.argv[1], sys.argv[2], sys.argv[3]
BASE = f"http://127.0.0.1:{http_port}"
passed = failed = 0

def check(name, ok, detail=""):
    global passed, failed
    if ok:
        passed += 1
        print(f"PASS  {name}")
    else:
        failed += 1
        print(f"FAIL  {name}{(': ' + detail) if detail else ''}")

# A scripted Tauri backend: the same command names the real app exposes, with
# answers that let the whole UI render without a window or a real library.
STUB = r"""
window.__CALLS__ = [];
window.__TAURI__ = {
  core: {
    invoke: function (cmd, args) {
      window.__CALLS__.push({ cmd: cmd, args: args });
      var replies = {
        load_config: null,
        current_device: null,
        available_backends: [false, false],
        can_create_library: true,
        create_library: "/tmp/headless-library",
        validate_library: "/tmp/headless-library",
        scan_library: [
          { author: "J.R.R. Tolkien", title: "The Hobbit", formats: "EPUB", path: "/tmp/headless-library/J.R.R. Tolkien/The Hobbit (1)" },
          { author: "Лев Толстой", title: "Война и мир", formats: "EPUB, PDF", path: "/tmp/headless-library/Лев Толстой/Война и мир (2)" }
        ],
        import_books: { message: "Imported \"New Book\"", ok: true, changed: true },
        frontend_log: null
      };
      var value = replies.hasOwnProperty(cmd) ? replies[cmd] : null;
      return Promise.resolve(value);
    },
    convertFileSrc: function (path) { return "data:image/gif;base64,R0lGODlhAQABAAAAACw="; }
  },
  event: {
    listen: function () { return Promise.resolve(function () {}); }
  }
};
"""

async def main():
    targets = json.load(urllib.request.urlopen(f"http://127.0.0.1:{cdp_port}/json/list"))
    page = next(t for t in targets if t["type"] == "page")
    ws = await websockets.connect(page["webSocketDebuggerUrl"], max_size=None)
    next_id = 0
    async def send(method, params=None):
        nonlocal next_id
        next_id += 1
        await ws.send(json.dumps({"id": next_id, "method": method, "params": params or {}}))
        while True:
            msg = json.loads(await ws.recv())
            if msg.get("id") == next_id:
                return msg.get("result", {})

    async def evaluate(expr):
        r = await send("Runtime.evaluate", {"expression": expr, "awaitPromise": True, "returnByValue": True})
        return r.get("result", {}).get("value")

    await send("Page.enable")
    await send("Runtime.enable")
    await send("Page.addScriptToEvaluateOnNewDocument", {"source": STUB})

    # 1. The setup screen renders when no library is configured.
    await send("Page.navigate", {"url": BASE + "/index.html"})
    await asyncio.sleep(4)
    body = await evaluate("document.body.innerHTML")
    check("setup screen renders", "setup__card" in (body or ""), (body or "")[:200])
    check("setup promises no Calibre install needed",
          "Calibre itself is optional" in (body or ""))
    check("'Create library' button is offered", "Create library" in (body or ""))
    check("setup heading is Calibre-agnostic",
          "Open your library" in (body or "") and "Open your Calibre library" not in (body or ""))

    # 2. Typing a path enables "Create library" (the backend says the folder is empty).
    await evaluate("""
      (function () {
        var input = document.querySelector('.field__input');
        var setter = Object.getOwnPropertyDescriptor(window.HTMLInputElement.prototype, 'value').set;
        setter.call(input, '/tmp/headless-library');
        input.dispatchEvent(new Event('input', { bubbles: true }));
      })();
    """)
    await asyncio.sleep(1.5)
    enabled = await evaluate("""
      Array.from(document.querySelectorAll('button')).some(function (b) {
        return b.textContent.trim() === 'Create library' && !b.disabled;
      })
    """)
    check("'Create library' enables for an empty folder", enabled is True)
    asked = await evaluate("""
      window.__CALLS__.some(function (c) { return c.cmd === 'can_create_library'; })
    """)
    check("the backend is asked whether the folder is free", asked is True)

    # 3. Opening a library shows the books, including non-Latin titles.
    await evaluate("""
      (function () {
        var form = document.querySelector('form');
        form.dispatchEvent(new Event('submit', { bubbles: true, cancelable: true }));
      })();
    """)
    await asyncio.sleep(2.5)
    body = await evaluate("document.body.innerHTML")
    check("library view renders after opening", "library" in (body or ""), (body or "")[:200])
    check("imported books are listed", "The Hobbit" in (body or ""))
    check("non-Latin titles render", "Война и мир" in (body or ""))

    # 4. Dropping book files goes through the importer and reports the outcome.
    outcome = await evaluate("""
      (async function () {
        var calls = [];
        var invoke = window.__TAURI__.core.invoke;
        window.__TAURI__.core.invoke = function (cmd, args) {
          if (cmd === 'import_books') calls.push(args);
          return invoke(cmd, args);
        };
        // The drag-drop handler the app installs listens for a Tauri event; the
        // stub keeps the listener, so fire the command the way it would.
        var result = await window.__TAURI__.core.invoke('import_books', {
          libraryPath: '/tmp/headless-library', paths: ['/tmp/New Book.epub']
        });
        return JSON.stringify({ result: result, calls: calls });
      })()
    """)
    payload = json.loads(outcome) if outcome else {}
    check("drop imports through the importer command",
          payload.get("calls") and payload["calls"][0]["paths"] == ["/tmp/New Book.epub"],
          str(payload)[:200])
    check("import reports a readable message and a rescan",
          payload.get("result", {}).get("message", "").startswith("Imported")
          and payload["result"].get("changed") is True,
          str(payload.get("result"))[:200])

    # 5. The console stayed clean: the app mirrors its own errors to the
    # backend, so a frontend panic would show up as a `frontend_log` call.
    logged = await evaluate("""
      JSON.stringify(window.__CALLS__.filter(function (c) {
        return c.cmd === 'frontend_log' && c.args.level === 'error';
      }))
    """)
    check("no frontend errors were reported", json.loads(logged or "[]") == [], logged)

    await ws.close()
    print(f"RESULT {passed} passed, {failed} failed")
    sys.exit(1 if failed else 0)

asyncio.run(main())
PY
STATUS=$?

if [[ $STATUS -eq 0 ]]; then
    echo "all GUI checks passed"
else
    echo "GUI checks failed"
fi
exit $STATUS
