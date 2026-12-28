//! Local handoff always publishes a fresh copy. No overwrite or implicit merge.
use crate::{USAGE, publish};
use notum_assets::{MAX_PACKAGE, source};
use notum_svg::{Result, pack_project};
use std::{ffi::OsString, fs, io::Read, path::Path};

pub(super) fn run(cmd: &str, mut args: impl Iterator<Item = OsString>) -> Result<()> {
    let input = args.next().ok_or(USAGE)?;
    let input = Path::new(&input);
    let flag = args.next().ok_or(USAGE)?;
    if cmd == "pack" && flag == "--inspect" && args.next().is_none() {
        let bytes = pack_project(input, &source(input)?)?;
        let length = u32::from_le_bytes(bytes[..4].try_into()?) as usize;
        println!("{}", std::str::from_utf8(&bytes[4..4 + length])?);
        return Ok(());
    }
    if flag != "--out" {
        return Err(USAGE.into());
    }
    let out = args.next().ok_or(USAGE)?;
    let out = Path::new(&out);
    if args.next().is_some() {
        return Err(USAGE.into());
    }
    if cmd == "unpack" {
        let bytes = read_package(input)?;
        let root = notum_svg::unpack_project(&bytes, out)?;
        println!("{}", root.display());
        return Ok(());
    }

    let text = source(input)?;
    let bytes = pack_project(input, &text)?;
    if source(input)? != text {
        return Err("manuscript changed during export".into());
    }
    let stem = input
        .file_stem()
        .and_then(|s| s.to_str())
        .ok_or("invalid source name")?;
    publish::generation(out, false, |files| {
        files.add(&format!("{stem}.notum-project"), &bytes)
    })
}

fn read_package(input: &Path) -> Result<Vec<u8>> {
    if input.extension().and_then(|x| x.to_str()) != Some("notum-project")
        || !input.is_file()
        || input.is_symlink()
    {
        return Err("expected a .notum-project file".into());
    }
    let mut bytes = Vec::new();
    fs::File::open(input)?
        .take(MAX_PACKAGE as u64 + 1)
        .read_to_end(&mut bytes)?;
    if bytes.len() > MAX_PACKAGE {
        return Err("oversized transfer".into());
    }
    Ok(bytes)
}

pub(super) fn reconcile(mut args: impl Iterator<Item = OsString>) -> Result<()> {
    let mut next = || read_package(Path::new(&args.next().ok_or(USAGE)?));
    let review = notum_publish::Review::new(&next()?, &next()?, &next()?)?;
    println!("{}", review.summary());
    let mut choice = None;
    let mut decisions = std::collections::BTreeMap::new();
    let mut destination = None;
    while let Some(flag) = args.next() {
        let value = args.next().ok_or(USAGE)?;
        match flag.to_str() {
            Some("--prefer") if choice.is_none() && decisions.is_empty() => {
                choice = Some(match value.to_str() {
                    Some("incoming") => true,
                    Some("local") => false,
                    _ => return Err("expected --prefer local or incoming".into()),
                })
            }
            Some("--incoming" | "--local") if choice.is_none() => {
                let name = value.into_string().map_err(|_| USAGE)?;
                if review.changes().get(&name) != Some(&notum_publish::Change::Conflict) {
                    return Err(format!("no conflict for {name:?}").into());
                }
                if decisions
                    .insert(name.clone(), flag == "--incoming")
                    .is_some()
                {
                    return Err(format!("duplicate decision for {name:?}").into());
                }
            }
            Some("--out") if destination.is_none() => destination = Some(value),
            _ => return Err(USAGE.into()),
        }
    }
    let Some(dest) = destination else {
        if choice.is_some() || !decisions.is_empty() {
            return Err("choose a new output folder with --out".into());
        }
        return Ok(());
    };
    let resolved = review.resolve_files(|name| decisions.get(name).copied().or(choice))?;
    publish::generation(Path::new(&dest), false, |files| {
        files.add("resolved.notum-project", &resolved)
    })
}
