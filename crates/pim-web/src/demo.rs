//! The website's demo: a made-up vault, encrypted under a random password and
//! only ever in the tab's memory. Dates are relative to today.
use jiff::ToSpan;
use pim_app::App;
use pim_core::sync::Record;
use serde_json::json;
use wasm_bindgen::prelude::*;

#[wasm_bindgen]
pub fn demo(password: &str) -> Result<(), JsValue> {
    crate::APP.with_borrow_mut(|a| {
        a.create_vault(password)?;
        fill(a)
    })
    .map_err(crate::err)
}

/// An item exactly as a sync would send it: encrypted by the same code.
#[wasm_bindgen]
pub fn sealed(id: &str) -> Result<Vec<u8>, JsValue> {
    crate::APP.with_borrow(|a| {
        let v = a.vault().ok_or("Locked.")?;
        let item = v.get(id.parse().map_err(|_| "Bad id.")?).map_err(|e| e.to_string())?;
        v.seal_record(&Record::Item { item: Box::new(item), version: None, rough: false }).map_err(|e| e.to_string())
    })
    .map_err(crate::err)
}

fn fill(app: &mut App) -> Result<(), String> {
    let today = jiff::ZonedDateTime::now().date();
    let day = |n: i64| today.saturating_add(n.days()).to_string();
    let file: serde_json::Value = serde_json::from_str(&app.add_file_bytes(include_bytes!("demo-lake.webp"), "Blue Lake.webp")?).map_err(|e| e.to_string())?;
    let img = format!("{}{}", app.image_prefix(), file["blob"].as_str().unwrap_or_default());
    for f in ["Travel/Camping", "Travel/City trips", "Home/Garden", "Home/Kitchen", "Reading"] { app.add_folder(f)?; }
    for (f, c) in [("Travel", 5), ("Home", 3), ("Reading", 8)] { app.set_folder_color(f, c)?; }
    let note = |app: &mut App, title: &str, folder: &str, html: &str| -> Result<String, String> {
        let id = app.create_item("note", title)?;
        app.save_item(&id, title, html, "")?;
        app.set_folder(&id, folder)?;
        Ok(id)
    };
    note(app, "Book club: spring list", "Reading", "<p>One a month, short ones first.</p><ul><li>The Snow Child</li><li>A Psalm for the Wild-Built</li><li>Braiding Sweetgrass</li></ul>")?;
    note(app, "Sourdough, take three", "Home/Kitchen", "<p>Longer rest this time: <b>14 hours</b> in the fridge.</p><ol><li>Feed the starter the night before</li><li>Mix, rest, fold four times</li><li>Bake at 475 °F with the lid on</li></ol>")?;
    note(app, "Three days in Lisbon", "Travel/City trips", "<p>Tram 28 early, before the crowds. Tiles museum on the second day.</p>")?;
    note(app, "Garden plan", "Home/Garden", "<h2>Raised beds</h2><p>Tomatoes along the south wall, basil in between.</p><table><tr><th>Bed</th><th>Crop</th></tr><tr><td>1</td><td>Tomatoes, basil</td></tr><tr><td>2</td><td>Peas, then beans</td></tr></table>")?;
    let tent = app.quick_add_task("Check the tent for holes ~Camping !high tomorrow", "view:all")?;
    let trip = note(app, "Weekend at Blue Lake", "Travel/Camping", &format!("<p><img src=\"{img}\" width=\"622\" height=\"218\"></p><p>Two nights by the water. Arrive before <b>4 PM</b>, the good spots go first.</p><h2>Pack</h2><ul><li class=\"checked\">Sleeping bags</li><li class=\"checked\">Stove and fuel</li><li class=\"unchecked\">Rain jackets</li><li class=\"unchecked\">Coffee. Do not forget the coffee.</li></ul><h2>Hikes</h2><table><tr><th>Trail</th><th>Miles</th><th>Climb</th></tr><tr><td>Lake loop</td><td>3.5</td><td>easy</td></tr><tr><td>Ridge lookout</td><td>6.2</td><td>1,400 ft</td></tr></table><p>Still to do: <a href=\"pim://task/{tent}\">Check the tent for holes</a></p>"))?;
    app.set_flag(&trip, "pinned", "true")?;
    // memos
    for (t, c, h, pin) in [
        ("Paint colors", "yellow", "<p>Kitchen: warm white. Hall: the darker of the two grays.</p>", false),
        ("Things to cook soon", "red", "<ul><li>Mushroom risotto</li><li>Lentil soup</li><li>Lemon chicken</li></ul>", false),
        ("Bike", "teal", "<p>Tires 60 psi. New chain in spring.</p>", false),
        ("Gift ideas", "purple", "<ul><li>Headlamp</li><li>Good gloves</li><li>Coffee grinder</li></ul>", false),
        ("Quote", "", "<p>“The mountains are calling and I must go.” John Muir</p>", false),
        ("Library books", "blue", "<ul><li class=\"unchecked\">Return the field guide</li><li class=\"checked\">Renew the cookbook</li></ul>", false),
        ("Blue Lake packing", "green", "<ul><li class=\"unchecked\">Rain jackets</li><li class=\"unchecked\">Coffee</li><li class=\"unchecked\">Map</li><li class=\"checked\">Sleeping bags</li><li class=\"checked\">Stove and fuel</li></ul>", true),
    ] {
        let id = app.create_item("memo", t)?;
        app.save_item(&id, t, h, "")?;
        if !c.is_empty() { app.set_flag(&id, "color", c)?; }
        if pin { app.set_flag(&id, "pinned", "true")?; }
    }
    // to-dos
    for t in ["Water the plants every 3 days ~Home", "Call the dentist 10am !medium ~Personal", "Renew library card ~Personal", "Pay rent 5pm !high every month ~Home"] {
        app.quick_add_task(t, "view:today")?;
    }
    for (t, d) in [("Book the campsite ~Camping !medium", 2), ("Order tomato seeds ~Home", 3), ("Dinner with Sam and Alex 7pm ~Personal", 4), ("Oil change ~Home", 6), ("Return the field guide ~Personal", 8), ("Finish photo album ~Personal", 11), ("Team lunch noon ~Personal", 13)] {
        app.quick_add_task(t, &format!("date:{}", day(d)))?;
    }
    for (t, d) in [("Send the holiday cards ~Personal", -27), ("Clean the gutters ~Home", -24), ("Movie night 7pm ~Personal", -22), ("Replace smoke alarm battery ~Home", -20), ("Vet appointment 9am !medium ~Personal", -18), ("Water the plants ~Home", -17), ("Buy hiking socks ~Camping", -14), ("Order firewood ~Home", -12), ("Call Grandma ~Personal", -11), ("Wrap gifts !high ~Personal", -8), ("Bake cookies ~Home", -7), ("Reserve library room ~Personal", -4), ("Water the plants ~Home", -3), ("Fix the bike light ~Home", -2)] {
        let id = app.quick_add_task(t, &format!("date:{}", day(d)))?;
        app.set_task_done(&id, true)?;
    }
    let pack = app.quick_add_task("Pack for Blue Lake ~Camping !high 6pm", "view:today")?;
    let s1 = app.add_subtask(&pack, "Tent and stakes")?;
    app.add_subtask(&pack, "Food for two days")?;
    app.add_subtask(&pack, "Fill the water jugs")?;
    app.set_task_done(&s1, true)?;
    // habits
    for (t, color, patch, miss) in [
        ("Walk outside", "#5fb99a", json!({}), vec![9, 17, 30]),
        ("Drink water", "#6ea8fe", json!({"goal":"count","target":8,"unit":"glasses"}), vec![4, 12, 21]),
        ("Read", "#9b87f5", json!({"goal":"minutes","target":20}), vec![3, 8, 15, 26]),
        ("Stretch", "#e5a050", json!({}), vec![2, 6, 7, 19]),
    ] {
        let id = app.create_habit(t)?;
        let mut p = patch; p["color"] = json!(color); p["start"] = json!(day(-75));
        app.update_habit(&id, &p.to_string())?;
        for n in 0..75i64 {
            if miss.contains(&n) || (n > 34 && n % 9 == 4) { continue; }
            let v = match t { "Drink water" => if n == 0 { "5" } else { "8" }, "Read" => if n == 0 { "10" } else { "25" }, _ => if t == "Stretch" && n == 0 { continue } else { "1" } };
            app.habit_check(&id, &day(-n), "set", v)?;
        }
    }
    // journal
    for (n, time, mood, place, weather, star, text) in [
        (31, "20:40", 3, "Home", "Rain, 41 °F", false, vec!["Rained all day. Made soup and finally sorted the bookshelf."]),
        (12, "21:15", 4, "Riverside Park", "Cloudy, 48 °F", false, vec!["Walked the long way home along the river. Saw a heron standing perfectly still for ten minutes."]),
        (5, "22:05", 5, "Sam's place", "Clear, 35 °F", true, vec!["Board games until late. I laughed so hard my face hurts."]),
        (2, "19:30", 4, "Home", "Snow, 30 °F", false, vec!["First loaf that really worked. The secret was patience, of course."]),
        (0, "08:10", 5, "Blue Lake", "Clear, 38 °F", true, vec!["Up before the sun. Mist on the water and not a sound except the loons.", "Coffee tastes better out here. We took the ridge trail and could see three valleys from the top.", "Want to come back in summer, with the canoe."]),
    ] {
        let id = app.create_journal_entry(&day(-n))?;
        let blocks: Vec<_> = text.iter().map(|t| json!({"i":-1,"kind":"paragraph","text":t})).collect();
        app.save_note_blocks(&id, "", &json!(blocks).to_string())?;
        app.update_journal(&id, &json!({"time":time,"mood":mood,"location":place,"weather":weather,"starred":star}).to_string())?;
    }
    for d in ["Mom's birthday 3/14/1958", "Alex's birthday 1/22/1990", "Wedding anniversary 6/18/2016", &format!("Blue Lake trip {}", today.saturating_add(23.days()).strftime("%-m/%-d/%Y"))] { app.create_date(d)?; }
    Ok(())
}
