//! Command-line tool for 360 / Botslab kids watches.
//!
//!   kidwatch-cli login +84 912345678          (prompts for the password, or reads $KIDWATCH_PASSWORD;
//!                                              tries the global server, then the European one)
//!   kidwatch-cli status                       (who is signed in, where the session file is)
//!   kidwatch-cli send [--to <watch>] <text>   (text message to the watch; <watch> = name or device id)
//!   kidwatch-cli send-sticker [--to <watch>] <id>                (a sticker of the watch, 1001 to 1024)
//!   kidwatch-cli send-image [--to <watch>] <file.jpg>            (a photo, JPEG, at most 1152 pixels a side)
//!   The four send commands take --group to write to the watch's family group and not to the watch alone.
//!   kidwatch-cli send-voice [--to <watch>] <file.amr>            (voice message from an AMR-NB file)
//!   kidwatch-cli send-voice [--to <watch>] --convert <audio>     (any audio file; converted first, needs ffmpeg)
//!   kidwatch-cli convert <audio> <out.amr>    (only the conversion: 8 kHz mono AMR-NB, 5.15 kbit/s)
//!   kidwatch-cli fetch-voice <voice_key> <out.amr>               (download a voice message of the chat)
//!   kidwatch-cli fetch-image <image_key> <out.jpg>               (download a picture of the chat)
//!   kidwatch-cli messages                     (chat history, as JSON)
//!   kidwatch-cli devices
//!   kidwatch-cli where [device_id]
//!   kidwatch-cli locate [device_id]           (ask for a fresh fix, then wait for it)
//!   kidwatch-cli history [device_id] 2026-12-15
//!   kidwatch-cli ring [device_id]
//!   kidwatch-cli wifi-scan [watch]            (Wi-Fi networks the watch sees now; the watch must be online)
//!   kidwatch-cli wifi-saved [watch]           (Wi-Fi networks configured on the watch from the app)
//!   kidwatch-cli groups
//!   kidwatch-cli calls [after_msg_id]         (call signalling messages)
//!   kidwatch-cli raw <GET|POST> <path> [k=v ...]
//!   kidwatch-cli region eu|global | logout
//!
//! Session file: ~/.config/kidwatch/session.json (or $KIDWATCH_SESSION). It holds the login token.
//! Debug traffic: --debug.

use kidwatch_api::{ChatTarget, Client, Region, State};
use std::{path::PathBuf, process::exit};

fn session_path() -> PathBuf {
    if let Some(p) = std::env::var_os("KIDWATCH_SESSION") {
        return PathBuf::from(p);
    }
    let base = std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("APPDATA").map(PathBuf::from))
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))
        .unwrap_or_else(|| PathBuf::from("."));
    base.join("kidwatch").join("session.json")
}

fn load() -> State {
    std::fs::read_to_string(session_path())
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_else(|| State::new(Region::Global))
}

fn save(c: &Client) {
    let p = session_path();
    if let Some(dir) = p.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    std::fs::write(&p, serde_json::to_string_pretty(&c.state()).unwrap()).expect("write session");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o600));
    }
}

fn die(e: impl std::fmt::Display) -> ! {
    eprintln!("error: {e}");
    exit(1)
}

/// The watch named by `arg` (device id, or name without regard to case), or the first one of the account.
async fn pick_device(c: &Client, arg: Option<&String>) -> String {
    let devs = c.devices().await.unwrap_or_else(|e| die(e));
    match arg {
        None => devs.first().map(|d| d.device_id.clone()).unwrap_or_else(|| die("no watch bound to this account")),
        Some(a) => devs
            .iter()
            .find(|d| d.device_id == *a || d.nickname.as_deref().is_some_and(|n| n.eq_ignore_ascii_case(a)))
            .map(|d| d.device_id.clone())
            .unwrap_or_else(|| die(format!("no watch called {a} on this account"))),
    }
}

/// Removes `--name <value>` from the arguments and returns the value.
fn take_opt(rest: &mut Vec<String>, name: &str) -> Option<String> {
    let i = rest.iter().position(|a| a == name)?;
    if i + 1 >= rest.len() {
        die(format!("{name} needs a value"))
    }
    let v = rest.remove(i + 1);
    rest.remove(i);
    Some(v)
}

/// Removes `--group` from the arguments; with it the message goes to the family group.
fn take_target(rest: &mut Vec<String>) -> ChatTarget {
    match rest.iter().position(|a| a == "--group") {
        Some(i) => {
            rest.remove(i);
            ChatTarget::Group
        }
        None => ChatTarget::Direct,
    }
}

/// The watch has a short limit on voice messages; the phone app stops recording at 15 s.
const VOICE_MAX_SECS: u64 = 15;

/// Any audio file to an AMR-NB file like the phone app's recordings (8 kHz mono, 5.15 kbit/s).
/// ffmpeg decodes and resamples; the AMR encoding is done here, because most ffmpeg builds cannot.
fn convert_to_amr(input: &str) -> Vec<u8> {
    use amr_nb::{rfc4867, Dtx, Encoder, Mode};
    if !std::path::Path::new(input).is_file() {
        die(format!("no such file: {input}"))
    }
    let out = std::process::Command::new("ffmpeg")
        .args(["-v", "error", "-nostdin", "-i", input, "-vn", "-ac", "1", "-ar", "8000", "-f", "s16le", "-"])
        .output()
        .unwrap_or_else(|e| die(format!("could not run ffmpeg ({e}); install it, or give an .amr file without --convert")));
    if !out.status.success() || out.stdout.len() < 320 {
        die(format!("ffmpeg could not read {input}: {}", String::from_utf8_lossy(&out.stderr).trim()))
    }
    let mut pcm: Vec<i16> = out.stdout.chunks_exact(2).map(|b| i16::from_le_bytes([b[0], b[1]])).collect();
    pcm.resize(pcm.len().div_ceil(160) * 160, 0);
    let mut enc = Encoder::new(Dtx::Off);
    let frames: Vec<rfc4867::Frame> = pcm.chunks_exact(160).map(|c| enc.encode(Mode::MR515, c.try_into().unwrap())).collect();
    rfc4867::write_storage(&frames).unwrap_or_else(|e| die(format!("AMR encoding failed: {e:?}")))
}

/// Prints the entries of a `wifi_list` (`ssid`, `mac`, `signal`), strongest first. Returns how many.
fn print_wifi(list: &serde_json::Value) -> usize {
    let mut rows: Vec<&serde_json::Value> = list.as_array().map(|a| a.iter().collect()).unwrap_or_default();
    let num = |v: &serde_json::Value| v.as_i64().or_else(|| v.as_str().and_then(|s| s.parse().ok()));
    rows.sort_by_key(|w| std::cmp::Reverse(num(&w["signal"]).unwrap_or(i64::MIN)));
    for w in &rows {
        let txt = |k: &str| w[k].as_str().map(str::to_string).unwrap_or_else(|| if w[k].is_null() { String::new() } else { w[k].to_string() });
        println!("{:>5}  {:17}  {}", txt("signal"), txt("mac"), txt("ssid"));
    }
    rows.len()
}

/// The `{seq, wifi_list}` object of a scan answer: in a pushed message it sits in `content`, sometimes as a JSON string.
fn wifi_answer(m: &serde_json::Value) -> Option<serde_json::Value> {
    for v in [m, &m["content"], &m["msg"]] {
        let v = match v.as_str() {
            Some(s) => serde_json::from_str(s).ok()?,
            None => v.clone(),
        };
        if v["wifi_list"].is_array() {
            return Some(v);
        }
    }
    None
}

fn print_pos(p: &kidwatch_api::Position) {
    println!(
        "{:.6},{:.6}  ±{}m  battery {}%  at {}  {}",
        p.lat,
        p.lng,
        p.rad.unwrap_or(0),
        p.battery.map_or("?".into(), |b| b.to_string()),
        p.locate_time.map_or("?".into(), |t| t.to_string()),
        p.addr.as_deref().unwrap_or("")
    );
    println!("  https://www.openstreetmap.org/?mlat={0}&mlon={1}#map=17/{0}/{1}", p.lat, p.lng);
}

#[tokio::main]
async fn main() {
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    let debug = args.iter().any(|a| a == "--debug");
    args.retain(|a| a != "--debug");
    let Some(cmd) = args.first().cloned() else {
        eprintln!("{}", include_str!("main.rs").lines().take_while(|l| l.starts_with("//!")).map(|l| l.trim_start_matches("//!")).collect::<Vec<_>>().join("\n"));
        exit(2)
    };
    let mut c = Client::new(load());
    if debug {
        c.set_debug(true);
    }
    let a1 = args.get(1);
    match cmd.as_str() {
        "region" => {
            c.set_region(match a1.map(String::as_str) {
                Some("eu") => Region::Eu,
                Some("global") => Region::Global,
                _ => die("region eu|global"),
            });
            save(&c);
        }
        "login" => {
            let (Some(cc), Some(phone)) = (args.get(1), args.get(2)) else { die("login <+country_code> <phone>") };
            let pw = match std::env::var("KIDWATCH_PASSWORD") {
                Ok(p) => p,
                Err(_) => rpassword::prompt_password("Password: ").unwrap_or_else(|e| die(e)),
            };
            let tz = iana_time_zone::get_timezone().unwrap_or_else(|_| "Etc/UTC".into());
            let cc = format!("+{}", cc.trim_start_matches('+'));
            let phone = phone.trim_start_matches('0');
            // An account lives on one server only. 2605 = wrong number or password, which is also
            // what the other server answers.
            let first = c.state().region;
            let other = if first == Region::Global { Region::Eu } else { Region::Global };
            let mut r = c.login(&cc, phone, &pw, &tz).await;
            if matches!(r, Err(kidwatch_api::Error::Api { code: 2605, .. })) {
                c.set_region(other);
                r = c.login(&cc, phone, &pw, &tz).await;
                if r.is_err() {
                    c.set_region(first);
                }
            }
            save(&c);
            match r {
                Ok(s) => {
                    println!("logged in as {} (qid {})", s.nick_name.unwrap_or_default(), s.qid);
                    println!("session saved in {}", session_path().display());
                }
                Err(e) => die(e),
            }
            return;
        }
        "status" => {
            println!("session file: {}", session_path().display());
            match c.session() {
                Some(s) => println!("logged in as {} (qid {})", s.nick_name.clone().unwrap_or_default(), s.qid),
                None => println!("not logged in"),
            }
            return;
        }
        "logout" => {
            c.logout().await.ok();
            save(&c);
        }
        "devices" => {
            for d in c.devices().await.unwrap_or_else(|e| die(e)) {
                println!("{}  {}  phone {}  fw {}", d.device_id, d.nickname.unwrap_or_default(), d.pn.unwrap_or_default(), d.ver.unwrap_or_default());
            }
        }
        "where" => {
            let d = pick_device(&c, a1).await;
            match c.last_position(&d).await.unwrap_or_else(|e| die(e)) {
                Some(p) => print_pos(&p),
                None => println!("no position yet"),
            }
        }
        "locate" => {
            let d = pick_device(&c, a1).await;
            let before = c.last_position(&d).await.ok().flatten().and_then(|p| p.locate_time);
            c.request_locate(&d).await.unwrap_or_else(|e| die(e));
            eprint!("waiting for the watch");
            for _ in 0..12 {
                tokio::time::sleep(std::time::Duration::from_secs(5)).await;
                eprint!(".");
                if let Ok(Some(p)) = c.last_position(&d).await {
                    if p.locate_time != before {
                        eprintln!();
                        print_pos(&p);
                        save(&c);
                        return;
                    }
                }
            }
            eprintln!("\nno new fix within 60 s");
        }
        "history" => {
            let d = pick_device(&c, a1).await;
            let date = args.get(2).cloned().unwrap_or_else(|| die("history <device_id> <yyyy-mm-dd>"));
            for p in c.history(&d, &date).await.unwrap_or_else(|e| die(e)) {
                print_pos(&p);
            }
        }
        "ring" => {
            let d = pick_device(&c, a1).await;
            c.ring(&d, 30).await.unwrap_or_else(|e| die(e));
            println!("ringing");
        }
        "wifi-saved" => {
            let d = pick_device(&c, a1).await;
            let v = c.raw("settings/wifi/query", false, &[("device_id", d)]).await.unwrap_or_else(|e| die(e));
            match v["wifi_list"].as_array() {
                Some(l) if !l.is_empty() => println!("{}", serde_json::to_string_pretty(l).unwrap()),
                _ => println!("no Wi-Fi network is configured for this watch"),
            }
        }
        "wifi-scan" => {
            // The watch answers through the server: the request returns a sequence number, the list
            // comes later as a message of business type 40 (the phone app gets it by push).
            let d = pick_device(&c, a1).await;
            let newest = |v: &serde_json::Value| v["msg_list"].as_array().into_iter().flatten().filter_map(|m| m["msg_id"].as_i64()).max();
            let poll = |after: i64| {
                let c = &c;
                async move { c.raw("parents/getmsg", false, &[("msg_id", after.to_string()), ("length", "100".into()), ("msg_type", "40".into())]).await }
            };
            let mut after = poll(0).await.ok().as_ref().and_then(newest).unwrap_or(0);
            let v = c.raw("remotecontrol/wifilist", false, &[("device_id", d.clone())]).await.unwrap_or_else(|e| die(e));
            let seq = v["seq"].as_i64();
            if v["wifi_list"].as_array().is_some_and(|l| !l.is_empty()) {
                print_wifi(&v["wifi_list"]);
                return;
            }
            eprint!("waiting for the watch");
            for _ in 0..15 {
                tokio::time::sleep(std::time::Duration::from_secs(2)).await;
                eprint!(".");
                let Ok(r) = poll(after).await else { continue };
                after = newest(&r).unwrap_or(after);
                for m in r["msg_list"].as_array().into_iter().flatten() {
                    let Some(a) = wifi_answer(m) else { continue };
                    if seq.is_some() && a["seq"].as_i64().is_some() && a["seq"].as_i64() != seq {
                        continue;
                    }
                    eprintln!();
                    if print_wifi(&a["wifi_list"]) == 0 {
                        println!("the watch sees no Wi-Fi network");
                    }
                    return;
                }
            }
            eprintln!();
            die("no answer from the watch within 30 s")
        }
        "groups" => println!("{}", serde_json::to_string_pretty(&c.groups().await.unwrap_or_else(|e| die(e))).unwrap()),
        "contacts" => {
            let d = pick_device(&c, args.get(1)).await;
            println!("{}", serde_json::to_string_pretty(&c.contacts(&d).await.unwrap_or_else(|e| die(e))).unwrap())
        }
        "messages" => println!("{}", serde_json::to_string_pretty(&c.messages(0).await.unwrap_or_else(|e| die(e))).unwrap()),
        "send" | "say" => {
            let mut rest: Vec<String> = args[1..].to_vec();
            let to = take_opt(&mut rest, "--to");
            let target = take_target(&mut rest);
            let text = rest.join(" ");
            if text.trim().is_empty() {
                die("send [--to <watch>] <text>")
            }
            let d = pick_device(&c, to.as_ref()).await;
            c.send_text(&d, target, &text).await.unwrap_or_else(|e| die(e));
            println!("sent to {d}");
        }
        "send-voice" => {
            let mut rest: Vec<String> = args[1..].to_vec();
            let to = take_opt(&mut rest, "--to");
            let target = take_target(&mut rest);
            let amr = match take_opt(&mut rest, "--convert") {
                Some(input) if rest.is_empty() => convert_to_amr(&input),
                None if rest.len() == 1 => std::fs::read(&rest[0]).unwrap_or_else(|e| die(format!("{}: {e}", rest[0]))),
                _ => die("send-voice [--to <watch>] <file.amr>   or   send-voice [--to <watch>] --convert <audio file>"),
            };
            let ms = kidwatch_api::amr_duration_ms(&amr)
                .unwrap_or_else(|| die("this is not an AMR-NB file (8 kHz mono, starts with #!AMR); use --convert for other formats"));
            if ms > VOICE_MAX_SECS * 1000 {
                die(format!("the recording lasts {:.1} s; voice messages are limited to {VOICE_MAX_SECS} s", ms as f64 / 1000.0))
            }
            let d = pick_device(&c, to.as_ref()).await;
            let key = c.send_voice(&d, target, &amr).await.unwrap_or_else(|e| die(e));
            println!("sent {:.1} s of voice to {d} (voice_key {key})", ms as f64 / 1000.0);
        }
        "send-sticker" => {
            let mut rest: Vec<String> = args[1..].to_vec();
            let to = take_opt(&mut rest, "--to");
            let target = take_target(&mut rest);
            let Some(id) = rest.first().and_then(|s| s.parse::<u32>().ok()).filter(|_| rest.len() == 1) else {
                die("send-sticker [--to <watch>] [--group] <id>   (1001 to 1024, 1014 = thumbs up)")
            };
            let d = pick_device(&c, to.as_ref()).await;
            c.send_sticker(&d, target, id).await.unwrap_or_else(|e| die(e));
            println!("sent sticker {id} to {d}");
        }
        "send-image" => {
            let mut rest: Vec<String> = args[1..].to_vec();
            let to = take_opt(&mut rest, "--to");
            let target = take_target(&mut rest);
            if rest.len() != 1 {
                die("send-image [--to <watch>] [--group] <file.jpg>")
            }
            let jpeg = std::fs::read(&rest[0]).unwrap_or_else(|e| die(format!("{}: {e}", rest[0])));
            let d = pick_device(&c, to.as_ref()).await;
            let r = c.send_image(&d, target, &jpeg).await.unwrap_or_else(|e| die(e));
            println!("sent {} bytes to {d}: {r}", jpeg.len());
        }
        "convert" => {
            let (Some(input), Some(output)) = (args.get(1), args.get(2)) else { die("convert <audio file> <out.amr>") };
            let amr = convert_to_amr(input);
            std::fs::write(output, &amr).unwrap_or_else(|e| die(format!("{output}: {e}")));
            let ms = kidwatch_api::amr_duration_ms(&amr).unwrap_or(0);
            println!("{output}: {:.1} s, {} bytes", ms as f64 / 1000.0, amr.len());
            return;
        }
        "fetch-voice" => {
            let (Some(key), Some(output)) = (args.get(1), args.get(2)) else { die("fetch-voice <voice_key> <out.amr>") };
            let amr = c.fetch_voice(key).await.unwrap_or_else(|e| die(e));
            std::fs::write(output, &amr).unwrap_or_else(|e| die(format!("{output}: {e}")));
            println!("{output}: {} bytes", amr.len());
        }
        "fetch-image" => {
            let (Some(key), Some(output)) = (args.get(1), args.get(2)) else { die("fetch-image <image_key> <out.jpg>") };
            let img = c.fetch_image(key).await.unwrap_or_else(|e| die(e));
            std::fs::write(output, &img).unwrap_or_else(|e| die(format!("{output}: {e}")));
            println!("{output}: {} bytes", img.len());
        }
        "calls" => {
            let after = a1.and_then(|s| s.parse().ok()).unwrap_or(0);
            for m in c.call_messages(after).await.unwrap_or_else(|e| die(e)) {
                println!("{} at {}  {}", m.id, m.push_time, serde_json::to_string(&m.msg).unwrap());
            }
        }
        "raw" => {
            let (Some(m), Some(path)) = (args.get(1), args.get(2)) else { die("raw GET|POST <path> [k=v...]") };
            let kv: Vec<(String, String)> = args[3..]
                .iter()
                .filter_map(|s| s.split_once('=').map(|(k, v)| (k.to_string(), v.to_string())))
                .collect();
            let params: Vec<(&str, String)> = kv.iter().map(|(k, v)| (k.as_str(), v.clone())).collect();
            let v = c.raw(path, m.eq_ignore_ascii_case("GET"), &params).await.unwrap_or_else(|e| die(e));
            println!("{}", serde_json::to_string_pretty(&v).unwrap());
        }
        _ => die(format!("unknown command {cmd}")),
    }
    save(&c);
}
