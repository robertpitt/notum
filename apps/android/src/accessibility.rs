//! Report only visible GPUI controls to Android's virtual view provider. The
//! native editor and WebView already supply their own accessibility trees.
use crate::{Command, document::Document};
use gpui::{Div, Stateful, canvas, prelude::*};
use std::sync::{Arc, Weak};
use std::{cell::RefCell, rc::Rc};

#[derive(Default)]
pub struct Controls {
    active: bool,
    reading: bool,
    text: Option<(Weak<Document>, usize, String)>,
    frame: Rc<RefCell<Frame>>,
}

#[derive(Default)]
struct Frame {
    nodes: Vec<(String, [i32; 4], bool)>,
    commands: Vec<Option<Command>>,
    previous: String,
}

impl Controls {
    pub fn enable(&mut self, enabled: bool, reading: bool) {
        self.active = enabled;
        self.reading = reading;
        self.text = None;
        self.frame = Rc::default();
    }

    /// Only inspect the current revision's page map when a screen reader
    /// requests touch exploration. Never speak text from an outdated preview.
    pub fn page(
        &mut self,
        preview: Stateful<Div>,
        doc: Option<&Arc<Document>>,
        source: &str,
        index: usize,
    ) -> Stateful<Div> {
        let Some(doc) = doc.filter(|_| self.active && self.reading) else {
            return preview;
        };
        let key = Arc::downgrade(doc);
        if self
            .text
            .as_ref()
            .is_none_or(|(old, page, _)| !old.ptr_eq(&key) || *page != index)
        {
            let mut label = format!("Page {} of {}.", index + 1, doc.pages.len());
            for row in doc.rows.iter().filter(|r| r.page == index + 1) {
                if let Some(word) = source.get(row.span.clone()) {
                    if label.len() + word.len() > 8192 {
                        break;
                    }
                    label.push(' ');
                    label.push_str(word);
                }
            }
            self.text = Some((key, index, label));
        }
        if let Some((_, _, label)) = &self.text {
            self.node(preview, label.clone(), None)
        } else {
            preview
        }
    }

    pub fn command(&self, action: &str) -> Option<Command> {
        let (index, label) = action.split_once('/')?;
        let index = index.parse::<usize>().ok()?;
        let frame = self.frame.borrow();
        if label != frame.nodes.get(index)?.0 {
            return None;
        }
        frame.commands.get(index).cloned().flatten()
    }

    pub fn start(&self) {
        if self.active {
            let mut frame = self.frame.borrow_mut();
            frame.nodes.clear();
            frame.commands.clear();
        }
    }

    pub fn finish(&self, root: Div) -> Div {
        if !self.active {
            return root;
        }
        let frame = self.frame.clone();
        root.child(
            canvas(
                |_, _, _| (),
                move |_, _, _, _| {
                    let mut frame = frame.borrow_mut();
                    if let Ok(json) = serde_json::to_string(&frame.nodes)
                        && json != frame.previous
                    {
                        #[cfg(target_os = "android")]
                        crate::bridge::accessibility(&json);
                        frame.previous = json;
                    }
                },
            )
            .absolute()
            .size_full(),
        )
    }
}

pub trait Accessible {
    fn accessible(self, access: &Controls, label: &str, command: &Command) -> Self;
}

impl Accessible for Stateful<Div> {
    fn accessible(self, access: &Controls, label: &str, command: &Command) -> Self {
        if !access.active {
            return self;
        }
        access.node(
            self,
            label.chars().take(512).collect(),
            Some(command.clone()),
        )
    }
}

impl Controls {
    fn node(&self, view: Stateful<Div>, name: String, command: Option<Command>) -> Stateful<Div> {
        let frame = self.frame.clone();
        view.child(
            canvas(
                move |bounds, window, _| {
                    let rect = bounds.intersect(&window.content_mask().bounds);
                    let pixel =
                        |p: gpui::Pixels| (f32::from(p) * window.scale_factor()).round() as i32;
                    let bounds = [
                        pixel(rect.left()),
                        pixel(rect.top()),
                        pixel(rect.right()),
                        pixel(rect.bottom()),
                    ];
                    if bounds[0] < bounds[2] && bounds[1] < bounds[3] {
                        let mut frame = frame.borrow_mut();
                        frame.nodes.push((name, bounds, command.is_some()));
                        frame.commands.push(command);
                    }
                },
                |_, _, _, _| {},
            )
            .absolute()
            .top_0()
            .left_0()
            .size_full(),
        )
    }
}
