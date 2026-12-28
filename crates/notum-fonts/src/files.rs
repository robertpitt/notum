//! The offline package and standalone binary use the same pinned faces.
use std::{
    borrow::Cow,
    env,
    error::Error,
    fs,
    path::{Path, PathBuf},
};
type Result<T> = std::result::Result<T, Box<dyn Error>>;
pub const NAMES: [&str; 4] = [
    "lmroman10-regular.otf",
    "lmroman10-bold.otf",
    "lmroman10-italic.otf",
    "latinmodern-math.otf",
];
static EMBEDDED: [&[u8]; 4] = [
    include_bytes!("../assets/lmroman10-regular.otf"),
    include_bytes!("../assets/lmroman10-bold.otf"),
    include_bytes!("../assets/lmroman10-italic.otf"),
    include_bytes!("../assets/latinmodern-math.otf"),
];

/// The fixed-width face for code. Every family shares it.
pub const MONO_NAME: &str = "lmmono10-regular.otf";
static MONO: &[u8] = include_bytes!("../assets/lmmono10-regular.otf");

static PAGELLA: [&[u8]; 4] = [
    include_bytes!("../assets/texgyrepagella-regular.otf"),
    include_bytes!("../assets/texgyrepagella-bold.otf"),
    include_bytes!("../assets/texgyrepagella-italic.otf"),
    include_bytes!("../assets/texgyrepagella-math.otf"),
];

/// Family names are registry keys, never manuscript file paths.
fn selected(dir: &Path, family: &str, index: usize) -> Result<Cow<'static, [u8]>> {
    match family {
        "" => return read(dir, index),
        "latin-modern" => return Ok(Cow::Borrowed(EMBEDDED[index])),
        "pagella" => return Ok(Cow::Borrowed(PAGELLA[index])),
        _ => {}
    }
    if dir.as_os_str().is_empty()
        || family.len() > 64
        || !family.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_')
        || !family
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"_-".contains(&c))
    {
        return Err(format!(
            "unknown font family {family}, use latin-modern, pagella or a family registered in NOTUM_FONT_DIR"
        ).into());
    }
    let file = ["regular.otf", "bold.otf", "italic.otf", "math.otf"][index];
    let path = dir.join(family).join(file);
    let bytes = fs::read(path).map_err(|e| format!("font family {family}, {file}: {e}"))?;
    let face = ttf_parser::Face::parse(&bytes, 0)
        .map_err(|_| format!("invalid font in family {family}: {file}"))?;
    if index == 3 && face.tables().math.is_none() {
        return Err(format!("missing MATH table in family {family}: {file}").into());
    }
    Ok(Cow::Owned(bytes))
}

/// Identity of the complete bundled text, maths, mono and fallback set.
/// Lengths are little endian u64 so native and Wasm builds agree.
pub fn bundle_fingerprint() -> Result<&'static str> {
    use sha2::{Digest, Sha256};
    static ID: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    if let Some(id) = ID.get() {
        return Ok(id);
    }
    let mut hash = Sha256::new();
    for bytes in EMBEDDED
        .into_iter()
        .chain(PAGELLA)
        .chain([MONO])
        .chain(fallbacks()?)
    {
        hash.update((bytes.len() as u64).to_le_bytes());
        hash.update(bytes);
    }
    Ok(ID.get_or_init(|| format!("{:x}", hash.finalize())))
}

/// The fixed face used when converting text in imported vector graphics.
pub fn regular_face() -> &'static [u8] {
    EMBEDDED[0]
}

pub const FALLBACK_NAMES: [&str; 2] = ["NotumArabic-Regular.ttf", "NotumHan-Regular.ttf"];

/// Borrow the bundled faces in `FALLBACK_NAMES` order, independent of user
/// font overrides. Shared-resource builds verify the files on first access.
pub fn bundled_fallbacks() -> Result<[&'static [u8]; 2]> {
    fallbacks()
}

/// The release archive resolves its verified resources beside the executable.
/// Cargo supplies the source package location to `cargo run` and test binaries.
pub fn shared_fallback_dir() -> Result<Option<PathBuf>> {
    if !cfg!(feature = "shared-fallbacks") {
        return Ok(None);
    }
    let dir = env::current_exe()?.with_file_name("fonts");
    if !dir.exists()
        && let Some(manifest) = env::var_os("CARGO_MANIFEST_DIR")
    {
        let assets = PathBuf::from(manifest).join("../../crates/notum-fonts/assets");
        if assets.is_dir() {
            return Ok(Some(assets));
        }
    }
    Ok(Some(dir))
}

#[cfg(not(feature = "shared-fallbacks"))]
fn fallbacks() -> Result<[&'static [u8]; 2]> {
    Ok([
        include_bytes!("../assets/NotumArabic-Regular.ttf"),
        include_bytes!("../assets/NotumHan-Regular.ttf"),
    ])
}

#[cfg(feature = "shared-fallbacks")]
fn read_fallback(dir: &Path, name: &str) -> Result<Vec<u8>> {
    use sha2::{Digest, Sha256};
    let path = dir.join(name);
    let data = fs::read(&path).map_err(|e| {
        format!(
            "font {}: {e}. Keep the packaged fonts directory beside the executable",
            path.display()
        )
    })?;
    let checksum = format!("{:x}  {name}", Sha256::digest(&data));
    if !include_str!("../assets/SHA256SUMS")
        .lines()
        .any(|line| line == checksum)
    {
        return Err(format!("font checksum mismatch for {}", path.display()).into());
    }
    Ok(data)
}

#[cfg(feature = "shared-fallbacks")]
static FACES: std::sync::OnceLock<[Vec<u8>; 2]> = std::sync::OnceLock::new();

#[cfg(feature = "shared-fallbacks")]
fn fallbacks() -> Result<[&'static [u8]; 2]> {
    if FACES.get().is_none() {
        let dir = shared_fallback_dir()?.unwrap();
        let [arabic, han] = FALLBACK_NAMES.map(|name| read_fallback(&dir, name));
        // Failed reads never poison later attempts. A concurrent reader may
        // already have installed the same verified pair.
        let _ = FACES.set([arabic?, han?]);
    }
    Ok(FACES.get().unwrap().each_ref().map(Vec::as_slice))
}

// An editor cache lives in one process. An exact byte comparison identifies
// immutable packaged faces even when they arrived through a local override.
pub(super) fn embedded_index(bytes: &[u8]) -> Option<usize> {
    let matches = |face: &[u8]| std::ptr::eq(face, bytes) || face == bytes;
    EMBEDDED.into_iter().position(matches).or_else(|| {
        // An arbitrary FontSet supplied by a library caller must never start
        // reading external resources just to identify a cached face.
        #[cfg(feature = "shared-fallbacks")]
        let faces: &[&[u8]] = &FACES
            .get()
            .map(|f| f.each_ref().map(Vec::as_slice))
            .unwrap_or_default();
        #[cfg(not(feature = "shared-fallbacks"))]
        let faces: &[&[u8]] = &fallbacks().ok()?;
        faces
            .iter()
            .position(|face| matches(face))
            .map(|i| i + EMBEDDED.len())
            .or_else(|| matches(MONO).then_some(EMBEDDED.len() + FALLBACK_NAMES.len()))
    })
}

fn read(dir: &Path, index: usize) -> Result<Cow<'static, [u8]>> {
    if dir.as_os_str().is_empty() {
        return Ok(Cow::Borrowed(EMBEDDED[index]));
    }
    let path = dir.join(NAMES[index]);
    fs::read(&path).map(Cow::Owned).map_err(|e| {
        format!(
            "font {}: {e}. Check NOTUM_FONT_DIR or unset it to use embedded fonts",
            path.display()
        )
        .into()
    })
}

pub fn fallback_paths() -> Vec<PathBuf> {
    env::var_os("NOTUM_FALLBACK_FONTS")
        .map(|p| {
            env::split_paths(&p)
                .filter(|p| !p.as_os_str().is_empty())
                .collect()
        })
        .unwrap_or_default()
}

/// Borrow immutable bundled text faces and read external overrides for each revision.
pub fn text_faces(dir: &Path) -> Result<Vec<Cow<'static, [u8]>>> {
    family_faces(dir, "")
}

/// Resolve the independent OpenType MATH face for a registered family.
pub fn family_math(dir: &Path, name: &str) -> Result<Cow<'static, [u8]>> {
    selected(dir, name, 3)
}

/// Resolve regular, bold and italic faces followed by the usual text fallbacks.
/// The fixed-width code face is always last.
pub fn family_faces(dir: &Path, name: &str) -> Result<Vec<Cow<'static, [u8]>>> {
    let bytes = (0..3)
        .map(|i| selected(dir, name, i))
        .collect::<Result<Vec<_>>>()?;
    with_fallbacks(bytes)
}

/// Append configured fallbacks and the code face to a prepared family.
pub fn with_fallbacks(mut bytes: Vec<Cow<'static, [u8]>>) -> Result<Vec<Cow<'static, [u8]>>> {
    if bytes.len() != 3 {
        return Err("expected regular, bold and italic text faces".into());
    }
    let paths = fallback_paths();
    if paths.len() > 16 {
        return Err("at most 16 fallback fonts".into());
    }
    for path in paths {
        bytes.push(
            fs::read(&path)
                .map(Cow::Owned)
                .map_err(|e| format!("fallback font {}: {e}", path.display()))?,
        );
    }
    // Explicitly supplied fonts have priority over the bundled fallbacks.
    bytes.extend(fallbacks()?.map(Cow::Borrowed));
    bytes.push(Cow::Borrowed(MONO));
    Ok(bytes)
}

/// Borrow the bundled mathematical face unless a directory override is active.
pub fn math_face(dir: &Path) -> Result<Cow<'static, [u8]>> {
    read(dir, 3)
}

/// Load independently mutable font bytes for editing or subsetting.
pub fn load(dir: &Path) -> Result<Vec<Vec<u8>>> {
    Ok(text_faces(dir)?.into_iter().map(Cow::into_owned).collect())
}

pub fn math(dir: &Path) -> Result<Vec<u8>> {
    math_face(dir).map(Cow::into_owned)
}
