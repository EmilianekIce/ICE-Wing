//! icewing-pack: narzędzia budujące dane z modu i źródeł otwartych.

mod abilities;
mod ability_report;
mod ability_src;
mod build;
mod check;
mod dial;
mod fetch;
mod genlut;
mod lua;
mod media;
mod modsrc;
mod overrides;
mod points;
mod report;
mod scope;
mod xwd2;
mod yasbsrc;

use std::path::PathBuf;
use std::process::ExitCode;

const USAGE: &str = "użycie:
  icewing-pack gen-lut --in <MoveLUT.lua> --out <movelut_data.rs>
  icewing-pack fetch [--dir scratch\\sources] [--yasb-rev <sha40>]
  icewing-pack build-data [--xwd2 scratch\\sources\\xwing-data2] [--points scratch\\sources\\xwing-points]
                          [--yasb scratch\\sources\\yasb] [--mod ref\\TTS_X-Wing2.0] [--out pack]
                          [--no-yasb] [--legacy] [--amg] [--epic] [--non-xwa]
  icewing-pack check-pack [pack]
  icewing-pack check-abilities [pack] [--list]
  icewing-pack build-media [--pack pack] [--mod ref\\TTS_X-Wing2.0] [--cache scratch\\media-cache]
                           [--threads 6] [--skip ships,cards,files,fonts,bases,icons,objectives]";

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let (name, result) = match args.first().map(String::as_str) {
        Some("gen-lut") => ("gen-lut", run_gen_lut(&args[1..])),
        Some("fetch") => ("fetch", run_fetch(&args[1..])),
        Some("build-data") => ("build-data", run_build_data(&args[1..])),
        Some("check-pack") => ("check-pack", run_check_pack(&args[1..])),
        Some("check-abilities") => ("check-abilities", ability_report::run(&args[1..])),
        Some("build-media") => ("build-media", run_build_media(&args[1..])),
        _ => {
            eprintln!("{USAGE}");
            return ExitCode::FAILURE;
        }
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("{name}: {e}");
            ExitCode::FAILURE
        }
    }
}

/// Pary `--klucz wartość`; nieznany klucz to błąd.
fn parse_opts(args: &[String], keys: &[&str]) -> Result<Vec<Option<String>>, String> {
    parse_args(args, keys, &[]).map(|(o, _)| o)
}

/// Pary `--klucz wartość` i flagi bez wartości; nieznany argument to błąd.
fn parse_args(
    args: &[String],
    keys: &[&str],
    flags: &[&str],
) -> Result<(Vec<Option<String>>, Vec<bool>), String> {
    let mut out = vec![None; keys.len()];
    let mut on = vec![false; flags.len()];
    let mut it = args.iter();
    while let Some(a) = it.next() {
        if let Some(i) = flags.iter().position(|k| *k == a) {
            on[i] = true;
            continue;
        }
        let Some(i) = keys.iter().position(|k| *k == a) else {
            return Err(format!("nieznany argument: {a}\n{USAGE}"));
        };
        out[i] = Some(
            it.next()
                .cloned()
                .ok_or_else(|| format!("brak wartości dla {a}"))?,
        );
    }
    Ok((out, on))
}

fn run_fetch(args: &[String]) -> Result<(), String> {
    let o = parse_opts(args, &["--dir", "--yasb-rev"])?;
    let dir = PathBuf::from(o[0].clone().unwrap_or_else(|| "scratch/sources".into()));
    fetch::run(&dir, o[1].as_deref())
}

fn run_build_data(args: &[String]) -> Result<(), String> {
    let (o, f) = parse_args(
        args,
        &["--xwd2", "--points", "--mod", "--out", "--yasb"],
        &["--no-yasb", "--legacy", "--amg", "--epic", "--non-xwa"],
    )?;
    let pick = |i: usize, def: &str| PathBuf::from(o[i].clone().unwrap_or_else(|| def.into()));
    build::run(&build::Args {
        xwd2: pick(0, "scratch/sources/xwing-data2"),
        points: pick(1, "scratch/sources/xwing-points"),
        mod_root: pick(2, "ref/TTS_X-Wing2.0"),
        out: pick(3, "pack"),
        yasb: (!f[0]).then(|| pick(4, "scratch/sources/yasb")),
        legacy: f[1],
        amg: f[2],
        epic: f[3],
        non_xwa: f[4],
        overrides: overrides::builtin()?,
        abilities: abilities::builtin()?,
        ability_specs: ability_src::builtin()?,
    })
}

fn run_check_pack(args: &[String]) -> Result<(), String> {
    let dir = match args {
        [] => PathBuf::from("pack"),
        [d] if !d.starts_with("--") => PathBuf::from(d),
        _ => {
            return Err(format!(
                "check-pack: oczekiwana jedna ścieżka paczki\n{USAGE}"
            ));
        }
    };
    check::run(&dir)
}

fn run_build_media(args: &[String]) -> Result<(), String> {
    let o = parse_opts(args, &["--pack", "--mod", "--cache", "--threads", "--skip"])?;
    let pick = |i: usize, def: &str| PathBuf::from(o[i].clone().unwrap_or_else(|| def.into()));
    let threads = match &o[3] {
        Some(t) => t
            .parse()
            .map_err(|_| format!("--threads: zła liczba '{t}'"))?,
        None => 6,
    };
    let skip: Vec<String> = o[4]
        .as_deref()
        .unwrap_or("")
        .split(',')
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .collect();
    if let Some(bad) = skip.iter().find(|s| {
        ![
            "ships",
            "cards",
            "files",
            "fonts",
            "bases",
            "icons",
            "objectives",
        ]
        .contains(&s.as_str())
    }) {
        return Err(format!(
            "--skip: nieznana część '{bad}' (ships, cards, files, fonts, bases, icons, objectives)"
        ));
    }
    media::run(&media::Args {
        pack: pick(0, "pack"),
        mod_root: pick(1, "ref/TTS_X-Wing2.0"),
        cache: pick(2, "scratch/media-cache"),
        threads,
        skip,
    })
}

fn run_gen_lut(args: &[String]) -> Result<(), String> {
    let o = parse_opts(args, &["--in", "--out"])?;
    let input = o[0].clone().ok_or("brak --in")?;
    let output = o[1].clone().ok_or("brak --out")?;
    let text = std::fs::read_to_string(&input).map_err(|e| format!("{input}: {e}"))?;
    let groups = genlut::parse(&text)?;
    let rs = genlut::render(&groups);
    std::fs::write(&output, rs).map_err(|e| format!("{output}: {e}"))?;
    let n: usize = groups.iter().map(|g| g.entries.len()).sum();
    println!("gen-lut: {} grup, {} wpisów -> {output}", groups.len(), n);
    Ok(())
}
