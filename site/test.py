"""Tries the built website in Chromium: the demo for real, and the page at
several widths. Prints one line per check; exit 1 if any failed.
  CHROMIUM=... python3 site/test.py <built site> <folder for pictures> [demo|page]
Without a third word it tries both; side by side is faster. PICTURES=1 also
writes sealed.txt, the encrypted bytes the page shows."""
import functools, http.server, json, os, sys, threading, time
from playwright.sync_api import sync_playwright

SITE, OUT, ONLY = os.path.abspath(sys.argv[1]), sys.argv[2], "".join(sys.argv[3:])
os.makedirs(OUT, exist_ok=True)
failed = 0
def check(name, ok, more=""):
    global failed
    failed += not ok
    print(("ok    " if ok else "FAIL  ") + name + (f"  [{more}]" if not ok else ""), flush=True)

class Quiet(http.server.SimpleHTTPRequestHandler):
    def log_message(self, *a): pass
class Files(http.server.ThreadingHTTPServer): daemon_threads = True
# Under /tenebrary/, as on GitHub Pages: shows links that need the root.
class Below(Quiet):
    def translate_path(self, p): return super().translate_path(p.removeprefix("/tenebrary")) if p.startswith("/tenebrary/") else "/nowhere"
server = Files(("127.0.0.1", 0), functools.partial(Below, directory=SITE))
threading.Thread(target=server.serve_forever, daemon=True).start()
URL = f"http://127.0.0.1:{server.server_port}/tenebrary/"

with sync_playwright() as p:
    b = p.chromium.launch(executable_path=os.environ["CHROMIUM"], args=["--disable-gpu"])
    problems, elsewhere, sent = [], [], []
    def context(**k):
        c = b.new_context(**k); c.set_default_timeout(6000)
        def request(r):
            if not r.url.startswith((URL, "blob:", "data:")): elsewhere.append(r.url)
            if r.method != "GET": sent.append(r.url)
        c.on("request", request)
        g = c.new_page()
        g.on("console", lambda m: problems.append(m.text) if m.type in ("error", "warning") else None)
        g.on("pageerror", lambda e: problems.append(str(e)))
        return c, g

    def demo():
        # ── the demo ──
        c, g = context(viewport={"width": 1280, "height": 760}, color_scheme="dark")
        t = time.time(); g.goto(URL + "demo/")
        g.wait_for_selector("html[data-ready]"); print(f"      demo ready in {time.time() - t:.1f} s")
        go = lambda n: (g.locator(f"nav [data-id={n}]").click(), g.wait_for_timeout(350))
        check("five sample notes", g.locator("article").count() == 5, g.locator("article").count())
        g.locator(".picture img").wait_for()
        check("the picture in the note shows", g.evaluate("document.querySelector('.picture img').naturalWidth") == 1244)
        g.wait_for_timeout(300); g.screenshot(path=f"{OUT}/demo-note.png")
        for n, least in (("memo", 7), ("task", 4), ("habit", 4), ("journal", 5), ("date", 4)):
            go(n); k = g.locator("article").count()
            check(f"{n}: sample items", k >= least, k); g.screenshot(path=f"{OUT}/demo-{n}.png")
        for scheme in ("light", "dark"):
            g.emulate_media(color_scheme=scheme); go("memo")
            g.get_by_label("Quick memo").fill("test " + scheme); g.get_by_role("button", name="Save", exact=True).click(); g.wait_for_timeout(400)
            m = g.locator("article", has_text="test " + scheme); m.click(); g.wait_for_timeout(300)
            look = lambda: m.evaluate("e => getComputedStyle(e).backgroundColor")
            plain = look(); seen = {plain}
            for color in ("red", "green", "blue"):
                g.get_by_label("Color").last.select_option(color); g.wait_for_timeout(400); seen.add(look())
            check(f"{scheme}: an open memo takes each color", len(seen) == 4, seen); g.screenshot(path=f"{OUT}/memo-color-{scheme}.png")
            g.get_by_title("Close", exact=True).click(); g.wait_for_timeout(300); check(f"{scheme}: and keeps it when closed", look() in seen - {plain}, look())
        go("task"); add = g.get_by_placeholder("Add a to-do"); add.fill("Buy oats tomorrow 9am !high"); add.press("Enter"); g.wait_for_timeout(400)
        g.get_by_label("List", exact=True).select_option("view:all"); g.wait_for_timeout(300)
        check("a typed to-do is understood", g.locator("article", has_text="Buy oats").filter(has_text="Tomorrow").count() == 1, g.locator("article", has_text="Buy oats").all_inner_texts())
        g.locator("article", has_text="Buy oats").locator(".check").first.click(); g.wait_for_timeout(300)
        check("ticking it off works", g.locator("article:not(.done)", has_text="Buy oats").count() == 0)
        go("note"); g.get_by_role("button", name="New note").click(); g.get_by_placeholder("Title").fill("My secret plan")
        g.wait_for_timeout(1500)
        check("a new note is saved", g.locator("article", has_text="My secret plan").count() == 1)
        g.get_by_role("button", name="What a server sees").click(); g.locator(".sealed").wait_for()
        raw = bytes.fromhex(g.locator(".sealed").inner_text())
        check("sealed: real bytes without the text", len(raw) > 100 and b"secret" not in raw, len(raw))
        g.screenshot(path=f"{OUT}/demo-sealed.png"); g.locator("dialog").get_by_role("button", name="Close").click()
        go("journal"); g.locator("article", has_text="Up before the sun").click(); g.get_by_role("button", name="What a server sees").click()
        if os.environ.get("PICTURES"): open(f"{OUT}/sealed.txt", "w").write(" ".join(g.locator(".sealed").inner_text().split()[:150]))
        g.locator("dialog").get_by_role("button", name="Close").click()
        g.get_by_role("button", name="Settings").first.click(); g.locator("dialog").wait_for(); check("settings say it's a demo", g.get_by_text("This is a demo").count() == 1); g.locator("dialog").get_by_role("button", name="Close").click()
        g.locator("nav .lock").click(); g.wait_for_timeout(300); g.wait_for_selector("html[data-ready]")
        check("starting over brings the sample back", g.locator("article").count() == 5 and not g.get_by_text("My secret plan").count())
        keys = g.evaluate("Object.keys(localStorage)"); check("nothing of the vault stays in the browser", set(keys) <= {"tenebrary-clock24"}, keys)
        c.close()

    def page():
        # ── the page ──
        for w, h, scheme in ((1440, 900, "light"), (1024, 768, "dark"), (768, 1024, "light"), (390, 844, "dark"), (320, 640, "light")):
            c, g = context(viewport={"width": w, "height": h}, color_scheme=scheme, has_touch=w < 500)
            g.goto(URL); g.wait_for_timeout(300)
            g.screenshot(path=f"{OUT}/page-{w}-top.png")
            check(f"{w}: no sideways scrolling", g.evaluate("document.documentElement.scrollWidth <= innerWidth"), g.evaluate("document.documentElement.scrollWidth"))
            g.goto(URL + "encryption.html"); g.screenshot(path=f"{OUT}/encryption-{w}.png", full_page=True)
            check(f"{w}: the encryption page fits and is complete", g.evaluate("document.documentElement.scrollWidth <= innerWidth") and g.locator(".doc h2").count() >= 8 and not g.get_by_text("@CONTENT@").count())
            bad = g.evaluate("[...document.querySelectorAll('.doc a')].map(a => a.getAttribute('href')).filter(h => !h.startsWith('https://'))"); check(f"{w}: its links lead somewhere", not bad, bad)
            g.goto(URL); g.wait_for_timeout(300)
            g.evaluate("for (const i of document.images) i.loading = 'eager'"); g.wait_for_timeout(500)
            broken = g.evaluate("[...document.images].filter(i => !i.naturalWidth && i.offsetParent).map(i => i.src)"); check(f"{w}: all pictures load", not broken, broken)
            g.screenshot(path=f"{OUT}/page-{w}.png", full_page=True)
            if w in (1440, 390):
                g.locator("#hear").click(); g.wait_for_timeout(500)
                check(f"{w}: the recording plays", g.locator("#hear").inner_text() == "Stop" and g.url == URL, g.url)
                g.get_by_role("button", name="Habits").click()
                check(f"{w}: a book opens", g.locator("#b4").is_visible() and not g.locator("#b1").is_visible())
                g.locator("#b4 a").click(); g.wait_for_selector(".stage.on"); g.wait_for_timeout(1500)
                check(f"{w}: its link opens the demo at habits", g.frame_locator("iframe").get_by_text("Drink water").count() >= 1)
                g.screenshot(path=f"{OUT}/page-{w}-demo.png")
                g.get_by_role("button", name="Journal").click(); g.locator("#b5 a").click(); g.wait_for_timeout(1200)
                check(f"{w}: an open demo switches section", g.frame_locator("iframe").locator("nav [aria-current=page]").get_attribute("data-id") == "journal")
            c.close()
    if ONLY != "page": demo()
    if ONLY != "demo": page()
    check("no errors in the console", not problems, problems[:5])
    check("no requests to other sites", not elsewhere, elsewhere[:5])
    check("nothing is sent", not sent, sent[:5])
    b.close()
sys.exit(1 if failed else 0)
