//! Answers the open questions of the cloud trial with a real Google account. Use a spare one.
//!
//!   cargo run --release -p openclip-cloud --example trial -- <client.json> <what> [file or ID]
//!
//! `client.json` is what Google Cloud gives out for an OAuth client of the kind "Desktop app". It
//! stays outside the repository. Nothing about the sign-in is written to the drive.

use openclip_cloud::{
    drive::{Drive, Remote, Upload},
    files,
    sign_in::{Addresses, Client, SignIn},
};
use std::{
    error::Error,
    fs,
    io::{self, Write},
    path::{Path, PathBuf},
    sync::atomic::{AtomicBool, Ordering::Relaxed},
    time::{Duration, Instant},
};

const HELP: &str = "what to do:
  account          who is signed in, and how much is free
  upload <file>    send a file and prove it. Unplug the network meanwhile. Enter stops it
  resume <file>    go on with an upload that was stopped
  list             every clip, as a second PC would find it
  prove <file>     prove it 100 times, and say how long that takes
  trash <ID>       move a file to the trash, and say what Google then says about it
  share <ID>       make a link, and stop sharing after Enter
  download <ID>    get a file back into this folder
without a secret: add --no-secret, to see whether Google takes that";

fn main() -> Result<(), Box<dyn Error>> {
    let mut args: Vec<_> = std::env::args().skip(1).collect();
    let no_secret = args.iter().any(|a| a == "--no-secret");
    args.retain(|a| a != "--no-secret");
    let [client, what, rest @ ..] = args.as_slice() else { return Err(HELP.into()) };
    let target = rest.first().map(String::as_str).unwrap_or_default();

    let json: serde_json::Value = serde_json::from_slice(&fs::read(client)?)?;
    let mut client: Client = serde_json::from_value(json["installed"].clone())?;
    if no_secret {
        client.client_secret = None;
    }
    let stop = AtomicBool::new(false);
    let minutes = Duration::from_secs(5 * 60);
    let sign_in = SignIn::start(client, Addresses::default(), minutes, &stop, |url| {
        println!("Open this in a browser, and sign in with the spare account:\n\n{url}\n");
    })?;
    let drive = Drive::new(sign_in);
    println!("signed in");

    let started = Instant::now();
    match what.as_str() {
        "account" => println!("{:?}", drive.account()?),
        "list" => drive.clips()?.iter().for_each(|clip| println!("{clip:?}")),
        "upload" | "resume" => send(&drive, Path::new(target), what == "resume")?,
        "prove" => {
            let path = Path::new(target);
            let upload: Upload = serde_json::from_slice(&fs::read(kept(path))?)?;
            for n in 1..=100 {
                drive.prove(&upload, path, &stop)?;
                print!("\r{n} ");
                io::stdout().flush()?;
            }
        }
        "trash" => {
            drive.trash(target)?;
            println!("{:?}", drive.look_up(target)?);
        }
        "share" => {
            let share = drive.share(target)?;
            println!("{}\nEnter stops sharing", share.link);
            io::stdin().read_line(&mut String::new())?;
            drive.stop_sharing(&share)?;
        }
        "download" => {
            let remote: Remote = drive.look_up(target)?.ok_or("it isn't there")?;
            // The name comes from the cloud, so it must not lead to another folder.
            let name = Path::new(&remote.name).file_name().ok_or("it has no name")?;
            let path =
                drive.download(&remote, Path::new(name), &stop, |at| progress(at, &remote))?;
            println!("\n{}", path.display());
        }
        _ => return Err(HELP.into()),
    }
    println!("took {:.1?}", started.elapsed());
    Ok(())
}

fn send(drive: &Drive, path: &Path, resume: bool) -> Result<(), Box<dyn Error>> {
    static STOP: AtomicBool = AtomicBool::new(false);
    let mut upload: Upload = if resume {
        serde_json::from_slice(&fs::read(kept(path))?)?
    } else {
        let clip = files::permanent_id()?;
        let stem = path.file_stem().ok_or("it has no name")?.to_string_lossy();
        let folder = drive.folder(Some("Trial"), "2027-01")?;
        drive.prepare(path, &format!("{stem} [{clip}].mp4"), &folder, &clip, &STOP)?
    };
    std::thread::spawn(|| {
        if io::stdin().read_line(&mut String::new()).is_ok_and(|n| n > 0) {
            STOP.store(true, Relaxed);
        }
    });
    let started = Instant::now();
    let result = drive.upload(&mut upload, &STOP, |upload, at| {
        print!("\r{:.0?}: {at} of {} bytes   ", started.elapsed(), upload.bytes);
        let _ = io::stdout().flush();
        if let Err(e) = keep(upload) {
            eprintln!("\nresume won't work: {e}");
        }
    });
    println!();
    keep(&upload)?;
    println!("proven: {:?}", result?);
    Ok(())
}

/// Next to the file, so that `resume` finds it. It holds the address of the upload, which is good
/// for a week.
fn kept(path: &Path) -> PathBuf {
    path.with_extension("trial.json")
}

fn keep(upload: &Upload) -> Result<(), Box<dyn Error>> {
    Ok(fs::write(kept(&upload.path), serde_json::to_vec(upload)?)?)
}

fn progress(at: u64, remote: &Remote) {
    print!("\r{at} of {} bytes ", remote.size.unwrap_or_default());
    let _ = io::stdout().flush();
}
