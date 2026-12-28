//! Separate profile downloads use the same cached pages as standard PDF export.
use super::*;
use notum_pdf::Profile;

#[wasm_bindgen(module = "/web/projects.js")]
extern "C" {
    #[wasm_bindgen(catch)]
    async fn profile() -> Result<JsValue, JsValue>;
    #[wasm_bindgen(catch)]
    async fn review(settings: &str) -> Result<JsValue, JsValue>;

    type Options;
    #[wasm_bindgen(method, getter)]
    fn kind(this: &Options) -> String;
    #[wasm_bindgen(method, getter)]
    fn title(this: &Options) -> String;
    #[wasm_bindgen(method, getter)]
    fn condition(this: &Options) -> String;
    #[wasm_bindgen(method, getter)]
    fn bleed(this: &Options) -> f64;
    #[wasm_bindgen(method, getter)]
    fn rgb(this: &Options) -> Vec<u8>;
    #[wasm_bindgen(method, getter)]
    fn cmyk(this: &Options) -> Vec<u8>;
}

impl Workspace {
    pub(super) fn replay(&mut self, cx: &mut Context<Self>) {
        if self.exporting {
            return;
        }
        let name = self.name();
        let base = self.project.base();
        let approved = match notum_assets::BuildRequest::read(base, &name) {
            Ok(Some(settings)) => settings,
            result => {
                self.error = Some(result.err().map_or_else(
                    || format!("No {name}.settings.json in this project"),
                    |err| err.to_string(),
                ));
                cx.notify();
                return;
            }
        };
        let root = base.join(&name);
        let revision = self.revision;
        self.exporting = true;
        cx.spawn(async move |this, cx| {
            let options = match serde_json::to_string(&approved) {
                Ok(json) => review(&json).await,
                Err(e) => Err(e.to_string().into()),
            };
            let _ = this.update(cx, |app, cx| {
                app.exporting = false;
                let result = (|| -> notum_svg::Result<()> {
                    let value = options.map_err(message)?;
                    if value.is_null() {
                        return Ok(());
                    }
                    if app.revision != revision {
                        return Err("Document changed. Review the settings again.".into());
                    }
                    let options: Options = value.unchecked_into();
                    let rgb = approved.rgb_sha256.as_ref().map(|_| options.rgb());
                    let printer = approved.printer_sha256.as_ref().map(|_| options.cmyk());
                    let bytes = notum_publish::replay_confirmed(
                        &root,
                        &app.editor.read(cx).text().to_string(),
                        rgb.as_deref(),
                        printer.as_deref(),
                        &approved,
                    )?;
                    let filename = if approved.anonymous {
                        PathBuf::from("submission.delivery.zip")
                    } else {
                        Path::new(&name).with_extension("delivery.zip")
                    };
                    download(&filename.to_string_lossy(), &bytes).map_err(message)?;
                    app.status = "Project outputs requested for review".into();
                    Ok(())
                })();
                if let Err(error) = result {
                    app.error = Some(error.to_string());
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(crate) fn export_profile(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        if self.exporting || self.mapped_revision != Some(self.revision) || self.pages.is_empty() {
            self.error = Some("Wait for a valid preview before exporting".into());
            cx.notify();
            return;
        }
        let revision = self.revision;
        self.exporting = true;
        cx.spawn(async move |this, cx| {
            let settings = profile().await;
            let _ = this.update(cx, |app, cx| {
                app.exporting = false;
                let result = match settings {
                    Ok(value) if value.is_null() => return,
                    Ok(_) if app.revision != revision || app.mapped_revision != Some(revision) => {
                        Err("Document changed. Review the preview before exporting.".into())
                    }
                    Ok(value) => app
                        .download_profile(value.unchecked_into())
                        .map_err(|e| e.to_string()),
                    Err(e) => Err(message(e)),
                };
                match result {
                    Ok(()) => app.status = "PDF candidate requested for independent review".into(),
                    Err(e) => app.error = Some(e),
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn download_profile(&self, settings: Options) -> notum_svg::Result<()> {
        let title = &settings.title();
        let kind = settings.kind();
        let profile = match kind.as_str() {
            "ua1" => Profile::Ua1 { title },
            "a2u" => Profile::A2u {
                title,
                rgb: &settings.rgb(),
            },
            "press" => Profile::Press {
                title,
                rgb: &settings.rgb(),
                cmyk: &settings.cmyk(),
                condition: &settings.condition(),
                bleed_mm: settings.bleed(),
            },
            _ => return Err("Unknown PDF profile".into()),
        };
        let suffix = if kind == "press" { "proof" } else { &kind };
        let name = Path::new(&self.name()).with_extension(format!("{suffix}.pdf"));
        let pages = self.pages.iter().map(|p| p.as_str()).collect::<Vec<_>>();
        let output =
            notum_pdf::export_svg_in(&pages, &notum_svg::font_dir(), profile, self.project.base())?;
        download(&name.to_string_lossy(), &output).map_err(message)?;
        Ok(())
    }
}
