//! Development: receives web clips into a throwaway vault and prints them.
//! `cargo run -p pim-app --features clipper --example clip_receiver <new folder> <port>`
use std::sync::{Arc, Mutex};

use pim_app::clipper::{Listener, Outcome, Receiver, Settings};
use pim_core::{clip, Section, Vault};

struct Print(Mutex<Vault>);

impl Receiver for Print {
    fn locked(&self) -> bool {
        false
    }
    fn receive(&self, ready: clip::Ready) -> Outcome {
        let mut v = self.0.lock().unwrap();
        match clip::save(&mut v, ready) {
            Ok(true) => {
                let newest = v.list(Section::Note, false).unwrap().into_iter().max_by_key(|n| n.created).unwrap();
                println!("{}", serde_json::to_string(&v.get(newest.id).unwrap()).unwrap());
                Outcome::Saved
            }
            Ok(false) => Outcome::Already,
            Err(e) => Outcome::Failed(e.to_string()),
        }
    }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [dir, port] = args.as_slice() else { panic!("usage: clip_receiver <new folder> <port>") };
    let vault = Vault::create(std::path::Path::new(dir), "throwaway password").expect("a new vault");
    let mut set = Settings::default();
    println!("code {}", set.new_code());
    let _listener = Listener::start(port.parse().expect("a port"), &set.code_hash, Arc::new(Print(Mutex::new(vault)))).expect("listening");
    loop {
        std::thread::park();
    }
}
