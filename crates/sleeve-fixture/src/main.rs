//! Runs the fixture server: a stand-in Sonust for building and testing
//! Sleeve without a real music library.
//!
//! ```text
//! sleeve-fixture --bind 0.0.0.0:4533 --api-key KEY --user admin
//! ```
//!
//! Then point Sleeve's settings at `http://<this machine>:4533`. Over USB,
//! `adb reverse tcp:4533 tcp:4533` makes the same server reachable at
//! `http://127.0.0.1:4533` from the phone.
//!
//! Everything it prints is its own configuration: the credentials it was
//! started with, so a test can copy them. It never prints a client's request.

use std::process::ExitCode;

use sleeve_fixture::{Config, Fixture, start};

fn main() -> ExitCode {
    let mut config = Config::default();
    let mut bind = "127.0.0.1:4533".to_owned();

    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--bind" => bind = args.next().unwrap_or(bind),
            "--user" => config.user = args.next().unwrap_or(config.user),
            "--api-key" => config.api_key = args.next().unwrap_or(config.api_key),
            "--password" => {
                config.password = args.next().filter(|value| !value.is_empty());
            }
            "--albums" => {
                config.albums = args
                    .next()
                    .and_then(|value| value.parse().ok())
                    .unwrap_or(config.albums);
            }
            "--tracks" => {
                config.tracks_per_album = args
                    .next()
                    .and_then(|value| value.parse().ok())
                    .unwrap_or(config.tracks_per_album);
            }
            "--audio-secs" => {
                config.audio_secs = args
                    .next()
                    .and_then(|value| value.parse().ok())
                    .unwrap_or(config.audio_secs);
            }
            "--lossless-file" => {
                config.lossless_file = args.next().map(std::path::PathBuf::from);
            }
            "--help" | "-h" => {
                print_help();
                return ExitCode::SUCCESS;
            }
            other => {
                eprintln!("unknown option: {other}");
                print_help();
                return ExitCode::from(2);
            }
        }
    }

    let fixture = Fixture::new(config.clone());
    match start(&bind, fixture) {
        Ok(server) => {
            println!("sleeve-fixture listening on {}", server.url());
            println!("  user    {}", config.user);
            println!("  api key {}", config.api_key);
            println!(
                "  library {} albums x {} tracks, {}s of audio each",
                config.albums, config.tracks_per_album, config.audio_secs
            );
            println!(
                "  token auth (t/s): {}",
                if config.password.is_some() {
                    "enabled"
                } else {
                    "disabled"
                }
            );
            println!("press ctrl-c to stop");
            // The accept loop owns the work; keep the main thread alive.
            loop {
                std::thread::sleep(std::time::Duration::from_secs(60));
            }
        }
        Err(error) => {
            eprintln!("sleeve-fixture could not listen on {bind}: {error}");
            ExitCode::FAILURE
        }
    }
}

fn print_help() {
    println!(
        "sleeve-fixture — a stand-in Sonust server for Sleeve's tests and device checks\n\n\
         --bind ADDR        where to listen (default 127.0.0.1:4533)\n\
         --user NAME        the user clients must send (default admin)\n\
         --api-key KEY      the API key clients must send (default fixture-api-key)\n\
         --password SECRET      the password for t/s authentication (default fixture-password)\n\
         --albums N         how many albums the library has (default 24)\n\
         --tracks N         how many tracks each album has (default 8)\n\
         --audio-secs N     how long each track's audio is (default 30)\\n\\\n         --lossless-file P  a real FLAC file to serve as the lossless fallback\\n\\\n                            (default: the generated tone)"
    );
}
