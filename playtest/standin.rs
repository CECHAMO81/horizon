// Stand-in game for the launcher's Play test: talks through its pipes and stays until told to end. HZ_TEST_DIR holds the switches.
use std::{env, fs, io::Write, path::PathBuf, process, thread::sleep, time::Duration};
extern "system" { fn GetConsoleWindow() -> *mut std::ffi::c_void; }
fn main() {
    let t = PathBuf::from(env::var_os("HZ_TEST_DIR").expect("HZ_TEST_DIR"));
    let me = env::current_exe().unwrap();
    let args: Vec<String> = env::args().skip(1).collect();
    if args.iter().any(|a| a == "--launch-api") {
        let _ = fs::write(t.join(format!("asked-{}", process::id())), "");
        sleep(Duration::from_millis(700)); // long enough for a console window to show whose it is
        if t.join("slow").exists() { sleep(Duration::from_secs(6)); }
        print!("{}", fs::read_to_string(t.join("launch-api.json")).unwrap());
        if t.join("armed").exists() {
            // The next process creation finds a file that isn't a program.
            let _ = fs::remove_file(t.join("armed"));
            fs::rename(&me, me.with_file_name("moved-away.exe")).unwrap();
            fs::write(&me, b"not a program").unwrap();
        }
        return;
    }
    let console = unsafe { !GetConsoleWindow().is_null() };
    println!("PIPE-MARKER stdout from {}", me.display());
    eprintln!("PIPE-MARKER stderr, console window: {console}");
    let info = format!("{}\n{}\n{console}\n{}\n{}\n", process::id(), me.display(), env::current_dir().unwrap().display(), args.join(" "));
    fs::write(t.join("game.txt.new"), info).unwrap();
    fs::rename(t.join("game.txt.new"), t.join("game.txt")).unwrap();
    for i in 0.. {
        if let Ok(code) = fs::read_to_string(t.join("quit")) {
            let _ = fs::remove_file(t.join("quit"));
            println!("PIPE-MARKER last line, tick {i}");
            process::exit(code.trim().parse().unwrap_or(9));
        }
        // A game whose launcher closed keeps running though nobody reads its pipes.
        let _ = writeln!(std::io::stdout(), "PIPE-MARKER tick {i}");
        let _ = fs::write(t.join("tick"), i.to_string());
        sleep(Duration::from_millis(500));
        if i > 400 { process::exit(8); }
    }
}
