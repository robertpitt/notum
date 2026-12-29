//! Native file managers pass paths on the command line. Finder can also
//! deliver file URLs before the first window exists, or while it is open.
use super::*;

pub(super) fn open_requests(
    _app: &Application,
    paths: impl Iterator<Item = PathBuf>,
) -> async_channel::Receiver<PathBuf> {
    let (sender, receiver) = async_channel::unbounded();
    for path in paths {
        let _ = sender.try_send(path);
    }
    #[cfg(target_os = "macos")]
    _app.on_open_urls(move |urls| {
        for path in urls.iter().filter_map(|url| manuscript(url)) {
            let _ = sender.try_send(path);
        }
    });
    receiver
}

#[cfg(target_os = "macos")]
fn manuscript(url: &str) -> Option<PathBuf> {
    let url = url::Url::parse(url).ok()?;
    if url.scheme() != "file" || url.query().is_some() || url.fragment().is_some() {
        return None;
    }
    let path = url.to_file_path().ok()?;
    notum_assets::SourceKind::for_path(&path).map(|_| path)
}

pub(super) fn listen(
    incoming: async_channel::Receiver<PathBuf>,
    window: &mut Window,
    cx: &mut Context<Tabs>,
) {
    cx.spawn_in(window, async move |tabs, cx| {
        while let Ok(path) = incoming.recv().await {
            let result = tabs.update_in(cx, |tabs, window, cx| {
                window.activate_window();
                tabs.open(path, window, cx);
            });
            if result.is_err() {
                break;
            }
        }
    })
    .detach();
}

#[cfg(all(test, target_os = "macos"))]
mod tests {
    use super::manuscript;
    use std::path::Path;

    #[test]
    fn finder_decodes_local_filenames_once() {
        assert_eq!(
            manuscript("file:///tmp/%CE%B1%20%231%20%2525.notum").as_deref(),
            Some(Path::new("/tmp/α #1 %25.notum"))
        );
        for url in [
            "https://example.org/paper.notum",
            "file://remote/share/paper.notum",
            "file:///tmp/not-a-manuscript.zip",
            "file:///tmp/paper.notum?download=true",
            "invalid",
        ] {
            assert!(manuscript(url).is_none(), "{url}");
        }
    }
}
