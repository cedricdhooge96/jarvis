//! `stub-ssh`: the stub `ssh` of the engine's tests and `e2e-app`. No daemon, no network: it does
//! what a real `ssh` was seen to do (spec §4.1) on this machine.
//!
//! - It drops the options up to `--` and takes the next argument as the alias.
//! - The alias `down` prints `ssh: connect to host down port 22: Connection refused` to stderr
//!   and exits 255, as a real `ssh` that reaches no host does.
//! - Any other alias is a host whose home is `$STUB_SSH_HOME/<alias>`. `$STUB_SSH_BANNER`, when
//!   set, goes to stdout first, as a shell startup file that prints would. Then the arguments
//!   left, joined by spaces as a real `ssh` joins them, run under `sh -c` with that `HOME`; the
//!   stub becomes the `sh`, so its exit code is the command's and a kill reaches it.
//! - With `-L` among the options it is a QA tunnel (spec §4.8). `$STUB_SSH_LOG`, when set, gets its
//!   whole argv as one line. It binds the local port of `-L <port>:…` on `127.0.0.1`, as a real `ssh`
//!   does, and runs the remote command under `sh -c` on its own stdin, ending as that command ends:
//!   an EOF on the stdin of `cat` ends it and frees the port, and so does a kill. A port that is
//!   taken prints OpenSSH's lines under `ExitOnForwardFailure` (as known, not seen: no real sshd is
//!   run here) and exits 255. A connection whose first bytes are `cut` plays a lost link: `ssh`'s
//!   `ServerAlive` line and 255.

#[cfg(unix)]
fn main() -> std::process::ExitCode {
    use std::ffi::OsString;
    use std::os::unix::ffi::OsStringExt as _;
    use std::os::unix::process::CommandExt as _;
    use std::path::Path;
    use std::process::{Command, ExitCode};

    let options: Vec<OsString> = std::env::args_os()
        .skip(1)
        .take_while(|arg| arg != "--")
        .collect();
    let tunnel = options.iter().any(|option| option == "-L");
    let mut args = std::env::args_os().skip_while(|arg| arg != "--").skip(1);
    let Some(alias) = args.next() else {
        eprintln!("stub-ssh: no alias after --");
        return ExitCode::from(2);
    };
    if tunnel {
        log_argv();
    }
    if alias == "down" {
        eprintln!("ssh: connect to host down port 22: Connection refused");
        return ExitCode::from(255);
    }
    let command = args.map(OsString::into_vec).collect::<Vec<_>>().join(&b' ');
    let command = OsString::from_vec(command);
    if tunnel {
        return forward(&options, &alias, &command);
    }
    let Some(homes) = std::env::var_os("STUB_SSH_HOME") else {
        eprintln!("stub-ssh: STUB_SSH_HOME is not set");
        return ExitCode::from(2);
    };
    if let Some(banner) = std::env::var_os("STUB_SSH_BANNER") {
        println!("{}", banner.display());
    }
    let error = Command::new("sh")
        .arg("-c")
        .arg(command)
        .env("HOME", Path::new(&homes).join(alias))
        .exec();
    eprintln!("stub-ssh: sh did not start: {error}");
    ExitCode::from(255)
}

/// Adds this call's argv to `$STUB_SSH_LOG`, when set, as one line.
#[cfg(unix)]
fn log_argv() {
    use std::io::Write as _;

    let Some(log) = std::env::var_os("STUB_SSH_LOG") else {
        return;
    };
    let argv: Vec<String> = std::env::args_os()
        .skip(1)
        .map(|arg| arg.to_string_lossy().into_owned())
        .collect();
    let written = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(log)
        .and_then(|mut file| writeln!(file, "{}", argv.join(" ")));
    if let Err(error) = written {
        eprintln!("stub-ssh: the log did not take the argv: {error}");
    }
}

/// A QA tunnel: the local port of `-L` bound while `command` runs on this stdin.
#[cfg(unix)]
fn forward(
    options: &[std::ffi::OsString],
    alias: &std::ffi::OsStr,
    command: &std::ffi::OsStr,
) -> std::process::ExitCode {
    use std::io::Read as _;
    use std::net::TcpListener;
    use std::process::{Command, ExitCode};
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::time::Duration;

    let port = options
        .iter()
        .skip_while(|option| *option != "-L")
        .nth(1)
        .and_then(|spec| spec.to_str())
        .and_then(|spec| spec.split(':').next())
        .and_then(|port| port.parse::<u16>().ok());
    let Some(port) = port else {
        eprintln!("stub-ssh: no -L <port>:… among the options");
        return ExitCode::from(2);
    };
    let Ok(listener) = TcpListener::bind(("127.0.0.1", port)) else {
        eprintln!("bind [127.0.0.1]:{port}: Address already in use");
        eprintln!("channel_setup_fwd_listener_tcpip: cannot listen to port: {port}");
        eprintln!("Could not request local forwarding.");
        return ExitCode::from(255);
    };
    let cut = Arc::new(AtomicBool::new(false));
    let cutting = Arc::clone(&cut);
    std::thread::spawn(move || {
        for connection in listener.incoming().flatten() {
            let mut bytes = [0; 3];
            let _ = connection.set_read_timeout(Some(Duration::from_millis(200)));
            if (&connection).read_exact(&mut bytes).is_ok() && &bytes == b"cut" {
                cutting.store(true, Ordering::SeqCst);
            }
        }
    });
    let mut remote = match Command::new("sh").arg("-c").arg(command).spawn() {
        Ok(remote) => remote,
        Err(error) => {
            eprintln!("stub-ssh: sh did not start: {error}");
            return ExitCode::from(255);
        }
    };
    loop {
        if cut.load(Ordering::SeqCst) {
            let _ = remote.kill();
            let _ = remote.wait();
            eprintln!("Timeout, server {} not responding.", alias.display());
            return ExitCode::from(255);
        }
        match remote.try_wait() {
            Ok(Some(status)) => {
                let code = status.code().and_then(|code| u8::try_from(code).ok());
                return ExitCode::from(code.unwrap_or(255));
            }
            Ok(None) => std::thread::sleep(Duration::from_millis(20)),
            Err(error) => {
                eprintln!("stub-ssh: the remote command: {error}");
                return ExitCode::from(255);
            }
        }
    }
}

#[cfg(not(unix))]
fn main() -> std::process::ExitCode {
    eprintln!("stub-ssh: not on this OS");
    std::process::ExitCode::from(2)
}
