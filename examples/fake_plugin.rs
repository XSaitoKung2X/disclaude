use std::io::{BufRead, Write};

fn main() {
    let mut args = std::env::args().skip(1);
    let mode = args.next().unwrap_or_default();
    let out = args.next().expect("output file");
    let record = |line: &str| {
        let mut file = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&out)
            .unwrap();
        writeln!(file, "{line}").unwrap();
    };
    record("start");
    let stdin = std::io::stdin();
    let mut lines = stdin.lock().lines();
    if mode == "hang" {
        std::thread::sleep(std::time::Duration::from_secs(3600));
    }
    let Some(Ok(init)) = lines.next() else { return };
    record(&init);
    let mut stdout = std::io::stdout();
    writeln!(stdout, r#"{{"jsonrpc":"2.0","id":1,"result":{{}}}}"#).unwrap();
    stdout.flush().unwrap();
    match mode.as_str() {
        "crash" => std::process::exit(1),
        "noread" => std::thread::sleep(std::time::Duration::from_secs(3600)),
        _ => {}
    }
    writeln!(
        stdout,
        r#"{{"jsonrpc":"2.0","id":"q1","method":"state.snapshot"}}"#
    )
    .unwrap();
    stdout.flush().unwrap();
    for line in lines.map_while(Result::ok) {
        record(&line);
        if line.contains("\"shutdown\"") {
            break;
        }
    }
}
