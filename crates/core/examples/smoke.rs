// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 gillandghaz and Clichat contributors

//! End-to-end check against the real CLI: sign-in status, then one short
//! streamed turn. Run with: cargo run -p clichat-core --example smoke
use clichat_core::{auth, cli, errors};

fn main() {
    match auth::check() {
        Ok(s) => println!(
            "cli {} | signed in: {} | plan: {} | problem: {:?} | expires soon: {}",
            s.version,
            s.logged_in,
            s.plan_label(),
            s.problem(),
            s.expires_soon()
        ),
        Err(e) => {
            let x = errors::explain(e.kind(), e.to_string());
            println!("{}: {}", x.title, x.body);
            return;
        }
    }

    let opts = cli::StartOptions {
        cwd: std::env::temp_dir(),
        permission_mode: "default".into(),
        model: Some("haiku".into()),
        ..Default::default()
    };
    let mut s = cli::CliSession::start(&opts).expect("start");
    s.send(&cli::user_message("Reply with exactly: pong", &[])).unwrap();
    let mut text = String::new();
    while let Ok(ev) = s.events.recv_blocking() {
        match ev {
            cli::CliEvent::Json(v) => match v["type"].as_str() {
                Some("control_response") => println!(
                    "handshake: {} commands, {} models",
                    v["response"]["response"]["commands"].as_array().map_or(0, |a| a.len()),
                    v["response"]["response"]["models"].as_array().map_or(0, |a| a.len())
                ),
                Some("stream_event") if v["event"]["delta"]["type"] == "text_delta" => {
                    text.push_str(v["event"]["delta"]["text"].as_str().unwrap_or(""))
                }
                Some("result") => {
                    println!("streamed: {text:?} | error: {} | session: {}", v["is_error"], v["session_id"]);
                    break;
                }
                _ => {}
            },
            cli::CliEvent::Exited => break,
            cli::CliEvent::Stderr(_) => {}
        }
    }
}
