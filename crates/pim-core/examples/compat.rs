// Dev check: `compat create <dir>` / `compat open <dir>` — vault format compatibility across builds.
use pim_core::{Item, Section, Vault};
fn main() {
    let a: Vec<String> = std::env::args().collect();
    let dir = std::path::Path::new(&a[2]);
    let pw = "compat-password";
    match a[1].as_str() {
        "create" => {
            let mut v = Vault::create(dir, pw).unwrap();
            let mut it = Item::new(Section::Note, "compat note");
            v.put(&mut it).unwrap();
            let h = v.put_blob(b"blob bytes").unwrap();
            println!("created {} blob {}", it.id, h.0);
        }
        _ => {
            let v = Vault::open(dir, pw).unwrap();
            let items = v.list(Section::Note, false).unwrap();
            println!("opened: {} note(s), title {:?}", items.len(), items.first().map(|i| &i.title));
        }
    }
}
