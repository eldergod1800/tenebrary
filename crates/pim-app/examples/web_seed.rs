//! For trying the browser version: fills a new account on a test server, or
//! prints what another device sees there.
//!   web_seed fill  <url> <account> <password> <invite>
//!   web_seed edit  <url> <account> <password> <note title> <line to add>
//!   web_seed print <url> <account> <password>
use pim_app::{sync, App};
use serde_json::{json, Value};

fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let base = std::env::temp_dir().join(format!("tenebrary-seed-{}", uuid::Uuid::now_v7()));
    let mut app = App::new(base.join("vault"), base.join("cache"));
    if a[0] == "edit" {
        let (v, _) = sync::join(&base.join("vault"), &a[1], &a[2], &a[3]).unwrap();
        app.set_vault(v);
        let notes: Value = serde_json::from_str(&app.list_notes("*", "")).unwrap();
        let id = notes.as_array().unwrap().iter().find(|n| n["title"] == a[4]).unwrap()["id"].as_str().unwrap().to_string();
        let note: Value = serde_json::from_str(&app.note_blocks(&id)).unwrap();
        let mut blocks = vec![json!({ "i": -1, "kind": "paragraph", "text": a[5] })];
        blocks.extend(note["blocks"].as_array().unwrap().iter().cloned());
        app.save_note_blocks(&id, &a[4], &Value::Array(blocks).to_string()).unwrap();
        sync::run(app.vault_mut().unwrap()).unwrap();
    } else if a[0] == "print" {
        let (v, _) = sync::join(&base.join("vault"), &a[1], &a[2], &a[3]).unwrap();
        app.set_vault(v);
        let parse = |s: String| serde_json::from_str::<Value>(&s).unwrap();
        let mut out = json!({ "tasks": parse(app.list_tasks("view:all", "")), "completed": parse(app.list_tasks("view:completed", "")),
            "memos": parse(app.list_items("memo", "", false)), "habits": parse(app.list_habits("all", "")), "dates": parse(app.list_dates("all", "")), "trash": parse(app.trash_items()) });
        for (k, list) in [("notes", app.list_notes("*", "")), ("journal", app.list_journal("all", ""))] {
            out[k] = parse(list).as_array().unwrap().iter().map(|n| parse(app.note_blocks(n["id"].as_str().unwrap()))).collect();
        }
        println!("{out}");
    } else {
        app.create_vault(&a[3]).unwrap();
        let note = app.create_item("note", "Garden plan").unwrap();
        app.save_item(&note, "Garden plan", "<h2>Spring</h2><p>Plant <b>tomatoes</b> near the <a href=\"https://example.com/wall\">south wall</a> soon.</p><ul><li>Basil</li><li>Beans</li></ul><table><tr><td>Bed</td><td>Crop</td></tr><tr><td>1</td><td>Peas &lt;b&gt;</td></tr></table>", "").unwrap();
        let folder = app.add_folder("Home/Garden").unwrap();
        app.set_folder(&note, &folder).unwrap();
        let png = base.join("dot.png");
        std::fs::write(&png, pim_core::hex::decode("89504e470d0a1a0a0000000d49484452000000010000000108060000001f15c4890000000d49444154789c63606060f80f00010401005fe5c34b0000000049454e44ae426082").unwrap()).unwrap();
        let src = app.add_image(png.to_str().unwrap()).unwrap();
        let pic = app.create_item("note", "Picture note").unwrap();
        app.save_item(&pic, "Picture note", &format!("<p>Above</p><p><img src=\"{src}\"></p><p>Below</p>"), "").unwrap();
        app.create_item("note", "<img src=x onerror=alert(1)>").unwrap();
        let all = app.create_item("note", "Every kind of line").unwrap();
        app.save_item(&all, "Every kind of line", &format!("<h1>One</h1><h3>Three</h3><ol><li>First</li><li>Second 🌻 <b>bold</b><ol><li>Inside</li><li>Inside too</li></ol></li><li>Third</li></ol><p></p><p>Between</p><ol><li>Again</li><li>And again</li></ol><hr><blockquote><p>Said <i>so</i></p></blockquote><pre>let a = 1;\nlet b = 2;</pre><p><span style=\"color:#da4453\">Red</span> and <a href=\"pim://note/{note}\">the garden</a></p><ul><li>Dot<ul><li>Deeper</li></ul></li></ul>"), "").unwrap();
        let mut lines = serde_json::from_str::<Value>(&app.note_blocks(&all)).unwrap()["blocks"].as_array().unwrap().clone();
        lines.push(json!({ "i": -1, "kind": "callout", "text": "Mind this" }));
        lines.push(json!({ "i": -1, "kind": "check", "text": "Ticked", "checked": true }));
        app.save_note_blocks(&all, "Every kind of line", &Value::Array(lines).to_string()).unwrap();
        let memo = app.capture_memo("Wi-Fi at the cabin\npassword is on the fridge").unwrap();
        app.set_flag(&memo, "color", "green").unwrap();
        for t in ["Call Sam tomorrow 5pm", "Water the plants every day", "Pay rent !!!"] {
            app.quick_add_task(t, "view:today").unwrap();
        }
        app.create_habit("Stretch").unwrap();
        app.create_date("Mom's birthday 3/14/1958").unwrap();
        let j = app.create_journal_entry("").unwrap();
        app.save_note_blocks(&j, "", &json!([{ "i": -1, "kind": "paragraph", "text": "A quiet day." }]).to_string()).unwrap();
        let mut h = app.background_handle().unwrap();
        println!("{}", sync::setup(&mut h, &base.join("vault"), &a[1], &a[2], &a[3], &a[4]).unwrap().1);
    }
    std::fs::remove_dir_all(base).unwrap();
}
