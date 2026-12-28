//! The editable TeX copy never replaces or silently changes the original.
//! Compilation takes place in an isolated browser worker, never on a server.
use super::*;
use notum_latex::Template;
use web_sys::js_sys::{Array, Uint8Array};

#[wasm_bindgen(module = "/web/projects.js")]
extern "C" {
    #[wasm_bindgen(catch)]
    async fn choose_template(
        names: String,
        selected: &str,
        split: bool,
    ) -> Result<JsValue, JsValue>;
    #[wasm_bindgen(catch)]
    async fn edit_tex(project: TexDraft, name: String) -> Result<JsValue, JsValue>;
}

#[wasm_bindgen]
pub struct TexDraft(notum_latex::Project);

fn editable(path: &str) -> bool {
    matches!(
        path,
        "preamble.tex" | "bibliography/references.bib" | "references.bib"
    ) || (path.starts_with("chapters/") && path.ends_with(".tex"))
}

#[wasm_bindgen]
impl TexDraft {
    pub fn paths(&self) -> Vec<String> {
        let mut paths = vec!["main.tex".to_owned()];
        paths.extend(self.0.files.keys().filter(|name| editable(name)).cloned());
        paths
    }

    pub fn source(&self, path: &str) -> Result<String, String> {
        if path == "main.tex" {
            return Ok(self.0.source.clone());
        }
        let bytes = self
            .0
            .files
            .get(path)
            .filter(|_| editable(path))
            .ok_or("Unknown LaTeX source")?;
        String::from_utf8(bytes.clone()).map_err(|_| "Expected UTF-8 LaTeX source".into())
    }

    /// Only replace text in an existing generated entry. Both the ZIP writer
    /// and the proof worker consume this same draft, including binary assets.
    pub fn replace(&mut self, path: &str, source: String) -> Result<(), String> {
        if source.len() > notum_assets::MAX_SOURCE {
            return Err("LaTeX source exceeds 16 MiB".into());
        }
        if path == "main.tex" {
            self.0.source = source;
            return Ok(());
        }
        let total: usize = self.0.files.values().map(Vec::len).sum();
        let bytes = self
            .0
            .files
            .get_mut(path)
            .filter(|_| editable(path))
            .ok_or("Unknown LaTeX source")?;
        if total - bytes.len() + source.len() > 32 << 20 {
            return Err("LaTeX companions exceed 32 MiB".into());
        }
        *bytes = source.into_bytes();
        Ok(())
    }

    pub fn warnings(&self) -> String {
        self.0.warnings.join("\n")
    }

    pub fn companions(&self) -> Array {
        let entries = Array::new();
        for (name, contents) in &self.0.files {
            entries.push(&Array::of2(
                &name.into(),
                &Uint8Array::from(contents.as_slice()),
            ));
        }
        entries
    }

    pub fn archive(&self) -> Result<Vec<u8>, String> {
        self.0.zip().map_err(|err| err.to_string())
    }
}

impl Workspace {
    pub(super) fn typeset(&mut self, cx: &mut Context<Self>) {
        if self.exporting || self.mapped_revision != Some(self.revision) || self.pages.is_empty() {
            self.error = Some("Wait for a valid preview before compiling LaTeX".into());
            cx.notify();
            return;
        }
        let revision = self.revision;
        let selected = self.latex.template.name();
        let split = self.latex.split;
        let names = Template::ALL.map(|t| t.name()).join("\n");
        self.exporting = true;
        cx.spawn(async move |this, cx| {
            let result = async {
                let chosen = choose_template(names, selected, split)
                    .await
                    .map_err(message)?;
                if chosen.is_null() {
                    return Ok::<_, String>(());
                }
                let options = Array::from(&chosen);
                let name = options.get(0).as_string().ok_or("Invalid template")?;
                let split = options.get(1).as_bool().ok_or("Invalid chapter option")?;
                let template = Template::ALL
                    .into_iter()
                    .find(|t| t.name() == name)
                    .ok_or("Invalid template")?;
                let project = this
                    .update(cx, |app, cx| {
                        if app.revision != revision {
                            return Err("Source changed. Start the export again.".to_string());
                        }
                        app.tex_draft(template, split, cx)
                            .map_err(|err| err.to_string())
                    })
                    .map_err(|err| err.to_string())??;
                edit_tex(project, name).await.map_err(message)?;
                Ok(())
            }
            .await;
            let _ = this.update(cx, |app, cx| {
                app.exporting = false;
                if let Err(e) = result {
                    app.error = Some(e);
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn tex_draft(
        &self,
        template: Template,
        split: bool,
        cx: &Context<Self>,
    ) -> notum_svg::Result<TexDraft> {
        let base = self.project.base();
        let revision = self
            .revisions
            .snapshot(self.editor.read(cx).text(), self.revisions.kind());
        let (_, parsed) = revision.resolve(base)?;
        let mut config = self.latex;
        config.select(latex::Selection::Class(template));
        config.split = split;
        config.single = false;
        config.body = false;
        config.engine = None;
        let project = notum_latex::export_with(&parsed.paper, base, &config.settings())?;
        if project.source.len() > notum_assets::MAX_SOURCE {
            return Err("LaTeX source exceeds 16 MiB. Try splitting the project.".into());
        }
        if project.biber {
            return Err("Select a BibTeX style for offline compilation. Biber requires an external installation.".into());
        }
        Ok(TexDraft(project))
    }
}
