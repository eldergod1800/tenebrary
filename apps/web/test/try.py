"""The steps of try.sh. Prints one line per check; exit 1 if any failed."""
import json, os, signal, subprocess, sys, time
from playwright.sync_api import sync_playwright

URL, OUT, PW = os.environ["URL"], os.environ["OUT"], "a long test password"
failed = 0

def check(name, ok, more=""):
    global failed
    failed += not ok
    print(("ok    " if ok else "FAIL  ") + name + (f"  [{more}]" if not ok else ""), flush=True)

def other_device():
    return json.loads(subprocess.run(["target/release/examples/web_seed", "print", URL, "tester", PW], capture_output=True, text=True, check=True).stdout)

def until(f, seconds=8):
    end = time.time() + seconds
    while time.time() < end:
        if f(): return True
        time.sleep(0.1)
    return False

with sync_playwright() as p:
    b = p.chromium.launch(executable_path=os.environ["CHROMIUM"], args=["--disable-gpu"])
    ctx = b.new_context(viewport={"width": 1360, "height": 860}, color_scheme="dark")
    ctx.set_default_timeout(8000)
    page = ctx.new_page()
    problems, sent, elsewhere = [], [], []
    page.on("console", lambda m: problems.append(m.text) if m.type in ("error", "warning") else None)
    page.on("pageerror", lambda e: problems.append(str(e)))
    page.on("dialog", lambda d: d.accept())
    def request(r):
        if not r.url.startswith((URL, "blob:", "data:")): elsewhere.append(r.url)
        sent.append((r.url, json.dumps(r.headers) + (r.post_data_buffer or b"").decode("latin1")))
    ctx.on("request", request)
    shot = lambda n: page.screenshot(path=f"{OUT}/{n}.png")
    saved = lambda: until(lambda: page.locator(".status").inner_text() == "Saved")
    go = lambda n: (page.locator(f"nav [data-id={n}]").click(), page.wait_for_function("n => document.querySelector('nav [aria-current=page]').dataset.id === n", arg=n), page.wait_for_timeout(250))

    # first visit
    page.goto(URL)
    page.get_by_text("What to be careful about").wait_for()
    shot("1-welcome")
    check("the first page explains the encryption", all(page.get_by_text(t).count() for t in ("Your password isn't sent", "Nothing readable is left behind")) and page.locator("input").count() == 0)
    page.get_by_role("button", name="Continue to sign in").click()
    shot("2-sign-in")
    page.get_by_label("Account").fill("tester")
    page.get_by_label("Vault password").fill("the wrong password")
    page.get_by_role("button", name="Unlock").click()
    page.get_by_text("Wrong account or password").wait_for(timeout=15000)
    check("a wrong password is refused", True)
    page.get_by_label("Vault password").fill(PW)
    t = time.time()
    page.get_by_role("button", name="Unlock").click()
    page.locator("article").first.wait_for(timeout=20000)
    print(f"      unlocked in {time.time() - t:.1f} s")
    check("all four notes are listed", until(lambda: page.locator("article").count() == 4), page.locator("article").count())
    check("HTML in a title stays text", page.get_by_text("<img src=x onerror=alert(1)>").count() == 1)

    # every note opens, with all its lines
    for i in range(page.locator("article").count()):
        name = page.locator("article").nth(i).locator("b").inner_text()
        if name == "Picture note": continue   # has its own check
        page.locator("article").nth(i).click()
        check(f"opens: {name}", until(lambda: page.locator("textarea.title").count() == 1 and page.locator("textarea.title").input_value() == name, 3))
    page.locator("article", has_text="Every kind").click()
    page.wait_for_timeout(400); shot("3-every-kind")
    marks = [m for m in page.locator(".line.numbered .mark").all_inner_texts()]
    check("numbered lines count, also inside one another", marks == ["1.", "2.", "1.", "2.", "3.", "1.", "2."], marks)
    text = page.locator(".lines").inner_text() if page.locator(".lines").count() else ""
    check("every kind of line is there", all(t in text for t in ("One", "Second 🌻 bold", "Inside too", "Said so", "let b = 2;", "Red and the garden", "Deeper", "Mind this", "Ticked")), text)

    box = page.locator(".line", has_text="Ticked").bounding_box()
    check("a checkbox line has the full width", box["width"] > 500 and box["height"] < 40, box)

    # a note: formatting shown, edited, kept
    page.get_by_text("Garden plan").click()
    line = page.locator(".line .text", has_text="Plant tomatoes")
    line.wait_for()
    check("bold, link and table are shown", page.locator(".m-bold").inner_text() == "tomatoes" and page.locator('a[href="https://example.com/wall"]').count() == 1 and page.locator(".fixed td").nth(3).inner_text() == "Peas <b>")
    shot("3-note")
    line.click(position={"x": 3, "y": 8})
    page.keyboard.press("End")
    page.keyboard.type(" Water daily.")
    page.keyboard.press("Enter")
    page.keyboard.type("A second line")
    page.locator(".line .text", has_text="Beans").click()
    page.keyboard.press("End")
    page.keyboard.press("Enter")
    page.keyboard.type("Squash")
    check("the edit is saved", saved(), page.locator(".status").inner_text())
    n = next(x for x in other_device()["notes"] if x["title"] == "Garden plan")
    text = [(x["kind"], x["text"]) for x in n["blocks"]]
    check("another device gets the edit in order", text[1:3] == [("paragraph", "Plant tomatoes near the south wall soon. Water daily."), ("paragraph", "A second line")] and ("bullet", "Squash") == text[5], text)
    check("bold, link, table and folder survive it", [s["bold"] for s in n["blocks"][1]["spans"]] == [True, False] and n["blocks"][1]["spans"][1]["link"] == "https://example.com/wall" and any(x["kind"] == "table" for x in n["blocks"]) and n["folder"] == "Home/Garden", n["blocks"][1]["spans"])

    # a picture, fetched only when shown
    check("pictures aren't fetched until opened", not any("/v1/blobs/" in u for u, _ in sent))
    page.get_by_text("Picture note").click()
    page.locator(".picture img").wait_for(timeout=8000)
    check("the picture shows", page.evaluate("() => { const i = document.querySelector('.picture img'); return i.decode().then(() => i.naturalWidth) }") == 1)
    page.locator("input[type=file]").set_input_files({"name": "list.txt", "mimeType": "text/plain", "buffer": b"hello from the browser"})
    page.locator(".attached").wait_for()
    saved()
    with page.expect_download() as d: page.locator(".attached").click()
    check("an attached file comes back as it was", open(d.value.path(), "rb").read() == b"hello from the browser" and d.value.suggested_filename == "list.txt")
    n = next(x for x in other_device()["notes"] if x["title"] == "Picture note")
    check("picture and file are in the note", {"image", "file"} <= {x["kind"] for x in n["blocks"]}, n["blocks"])

    # a new note, trash and undo
    before = page.locator("article").count()
    page.get_by_role("button", name="New note").click()
    page.keyboard.type("  ")   # too early: must not press the button again
    page.wait_for_function("() => document.activeElement.matches('textarea.title')")
    check("one click makes one note", page.locator("article").count() == before + 1, page.locator("article").count())
    page.keyboard.press("Control+a"); page.keyboard.type("Made in the browser")
    page.keyboard.press("Enter")
    page.keyboard.type("First line")
    saved()
    page.get_by_title("Move to trash").click()
    page.get_by_role("button", name="Undo").click()
    check("trash and Undo", until(lambda: page.locator("article", has_text="Made in the browser").count() == 1))

    go("memo"); shot("4-memos")
    top = lambda: page.locator("article", has_text="Wi-Fi").evaluate("e => getComputedStyle(e).borderTopColor")
    check("a memo has its color from the apps", top() == "rgb(52, 89, 32)", top())
    page.locator("article", has_text="Wi-Fi").click(); page.get_by_label("Color").select_option("blue")
    check("a memo's color can be changed", until(lambda: top() == "rgb(45, 85, 94)"), top())
    page.get_by_label("Quick memo").fill("Browser memo\nwith text")
    page.get_by_role("button", name="Save", exact=True).click()
    check("quick memo", until(lambda: page.locator("article b", has_text="Browser memo").count() == 1))
    go("task"); shot("5-to-dos")
    add = page.get_by_placeholder("Add a to-do")
    add.fill("Buy stamps today 5pm"); add.press("Enter")
    check("a to-do with its time", until(lambda: page.locator("article", has_text="Buy stamps").locator(".today").count() == 1))
    page.locator("article", has_text="Pay rent").get_by_role("checkbox").click()
    check("ticking a to-do", until(lambda: page.locator("article", has_text="Pay rent").count() == 0))
    page.locator("article", has_text="Buy stamps").click()
    page.get_by_label("Due").fill("in 3 days"); page.get_by_label("Due").press("Tab")
    add = page.get_by_placeholder("Add a subtask"); add.fill("Find the envelope"); add.press("Enter")
    check("a subtask", until(lambda: page.locator(".sub").count() == 1))
    shot("6-to-do")
    go("habit")
    page.locator("article").get_by_role("checkbox").click()
    check("checking off a habit", until(lambda: page.locator("article [aria-checked=true]").count() == 1))
    page.locator("article").click(); page.locator(".history").wait_for(); shot("7-habit")
    go("journal")
    page.get_by_role("button", name="New entry").click()
    page.get_by_label("Mood").wait_for(); page.locator(".line").first.wait_for()
    page.locator(".line").first.click(); page.keyboard.type("Wrote this in a browser.")
    page.get_by_label("Mood").select_option("4"); shot("8-journal")
    go("date")
    add = page.get_by_placeholder("Add a date"); add.fill("Anniversary 6/2/2001"); add.press("Enter")
    check("an important date", until(lambda: page.locator("article", has_text="June 2, 2001").count() == 1))
    shot("9-dates")
    check("everything is saved", saved(), page.locator(".status").inner_text())
    o = other_device()
    for name, ok in {"memo": any(t["title"] == "Browser memo" for t in o["memos"]), "to-do with subtask and due day": any(t["title"] == "Buy stamps" and t["subtasks"] == 1 and t["due"] for t in o["tasks"]),
                     "ticked to-do": any(t["title"].startswith("Pay rent") for t in o["completed"]), "habit": o["habits"][0]["doneToday"], "dates": len(o["dates"]) == 2,
                     "journal": any(x["blocks"] and x["blocks"][0]["text"] == "Wrote this in a browser." for x in o["journal"])}.items():
        check(f"another device has the {name}", ok)

    # another device changes the note that is open here
    def edit(line): subprocess.run(["target/release/examples/web_seed", "edit", URL, "tester", PW, "Garden plan", line], check=True)
    texts = lambda n: [x["text"] for x in n["blocks"]]
    go("note"); page.locator("article", has_text="Garden plan").first.click(); page.locator(".line").first.wait_for()
    edit("From the phone"); page.locator(".status").click()
    check("a change from elsewhere shows up in the open note", until(lambda: page.locator(".line").first.inner_text() == "From the phone"))
    page.locator(".line .text", has_text="Squash").click(); page.keyboard.press("End"); page.keyboard.type(" and pumpkin"); saved()
    n = next(x for x in other_device()["notes"] if x["title"] == "Garden plan")
    check("writing on goes to the right line", texts(n)[0] == "From the phone" and "Squash and pumpkin" in texts(n) and any(s["bold"] for x in n["blocks"] for s in x["spans"]), texts(n))
    # … at the same moment as it's changed here
    edit("Phone again"); line = page.locator(".line .text", has_text="Basil"); line.click(); page.keyboard.press("End")
    page.locator(".status").evaluate("b => b.click()")
    page.keyboard.type(" (Genovese)", delay=5); page.wait_for_timeout(1500)
    check("the cursor stayed where it was", page.evaluate("() => document.activeElement.value") == "Basil (Genovese)", page.evaluate("() => document.activeElement.outerHTML"))
    page.locator(".status").click(); page.wait_for_timeout(300); saved()
    every = [t for n in other_device()["notes"] for t in texts(n)]
    check("changed on both at once: both are there, once, in one note", [every.count(t) for t in ("Phone again", "Basil (Genovese)", "Beans", "From the phone")] == [1] * 4 and "Basil" not in every, every)

    # two tabs
    two = ctx.new_page(); two.goto(URL)
    two.get_by_label("Vault password").fill(PW); two.get_by_role("button", name="Unlock").click()
    check("a second tab is refused", until(lambda: two.get_by_text("already open in another tab").count() == 1)); two.close()

    # the server is away
    go("date")
    ctx.set_offline(True)
    page.get_by_placeholder("Add a date").fill("Offline day 1/2/2027"); page.get_by_placeholder("Add a date").press("Enter")
    check("offline: it says the change isn't saved", until(lambda: "Not saved" in page.locator(".status").inner_text(), 10)); shot("10-offline")
    page.evaluate("() => localStorage.setItem('tenebrary-lock', '0.01')")
    hidden = page.locator("dialog.cover")
    check("left alone with something unsent: covered, not lost", until(lambda: hidden.count() == 1, 20)); shot("10-hidden")
    page.keyboard.press("Escape"); page.keyboard.press("Escape")
    hidden.locator("input").fill("not it"); hidden.get_by_role("button", name="Show").click()
    check("covered: a wrong password shows nothing", until(lambda: "Wrong password" in hidden.inner_text(), 10) and hidden.is_visible())
    page.evaluate("() => localStorage.removeItem('tenebrary-lock')")
    hidden.locator("input").fill(PW); hidden.get_by_role("button", name="Show").click()
    check("covered: the password shows everything again", until(lambda: hidden.count() == 0, 10) and page.locator("article", has_text="Offline day").count() == 1)
    ctx.set_offline(False)
    page.locator(".status").click()
    check("back online: it is saved", saved() and any(d["title"] == "Offline day" for d in other_device()["dates"]))

    # the server ends the session while something isn't sent yet
    subprocess.run(["target/release/pim-server", "sign-out", "tester"], check=True, capture_output=True)
    page.get_by_placeholder("Add a date").fill("Signed out day 1/3/2027"); page.get_by_placeholder("Add a date").press("Enter")
    page.locator("dialog input[type=password]").fill(PW); page.locator("dialog").get_by_role("button", name="Sign in").click()
    check("signed out by the server: sign in again, nothing lost", saved() and any(d["title"] == "Signed out day" for d in other_device()["dates"]))

    # what left the browser, and what stays in it
    body = "".join(x for _, x in sent)
    check("password and texts were never sent", not any(w in body for w in (PW, "Browser memo", "stamps", "Garden", "hello from the browser")))
    check("nothing was asked of any other server", not elsewhere, elsewhere)
    kept = page.evaluate("() => JSON.stringify(localStorage)")
    check("the browser keeps only account, device number and settings", set(json.loads(kept)) <= {"tenebrary-account", "tenebrary-device", "tenebrary-welcomed", "tenebrary-lock", "tenebrary-clock24"}, kept)
    first = json.loads(json.loads(kept)["tenebrary-device"])
    check("no databases, caches or cookies", page.evaluate("async () => (await indexedDB.databases()).length + (await caches.keys()).length + document.cookie.length") == 0)

    # lock, and come back
    page.locator("nav .lock").click()
    page.get_by_label("Vault password").wait_for(timeout=10000)
    check("locking takes everything off the page", "Browser memo" not in page.content() and page.locator("article").count() == 0 and page.get_by_label("Account").input_value() == "tester")
    page.set_viewport_size({"width": 390, "height": 800}); shot("11-phone-sign-in")
    page.get_by_label("Vault password").fill(PW); page.get_by_role("button", name="Unlock").click()
    page.locator("article").first.wait_for(timeout=20000); shot("12-phone-notes")
    page.locator("article", has_text="Garden plan").click(); page.locator(".line").first.wait_for(); shot("13-phone-note")
    now = json.loads(json.loads(page.evaluate("() => JSON.stringify(localStorage)"))["tenebrary-device"])
    check("the next visit is the same device", now[0] == first[0] and now[1] >= first[1], [first, now])
    page.emulate_media(color_scheme="light"); page.set_viewport_size({"width": 1360, "height": 860}); page.wait_for_timeout(200); shot("14-light")
    page.evaluate("() => localStorage.setItem('tenebrary-lock', '0.01')")
    check("it locks by itself", until(lambda: page.get_by_label("Vault password").count() == 1, 15) and page.locator("article").count() == 0)
    noise = [x for x in problems if "ERR_INTERNET_DISCONNECTED" not in x and "401" not in x]
    check("no errors in the console", not noise, noise)
    b.close()
print("all passed" if not failed else f"{failed} FAILED")
sys.exit(1 if failed else 0)
