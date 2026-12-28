//! Report only visible GPUI controls to Android's virtual view provider. The
//! native editor and WebView already supply their own accessibility trees.
mod reading;
use crate::{Command, Viewer, document::Document};
use gpui::{Context, Div, Stateful, Task, canvas, prelude::*};
use std::sync::{Arc, Weak};
use std::{cell::RefCell, rc::Rc};

#[derive(Default)]
pub struct Controls {
    active: bool,
    reading: bool,
    page: Option<PageReading>,
    frame: Rc<RefCell<Frame>>,
}

struct PageReading {
    document: Weak<Document>,
    index: usize,
    label: Option<String>,
    _task: Task<()>,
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
        self.page = None;
        self.frame = Rc::default();
    }

    /// Do not parse a page on the UI thread or speak a retained preview
    /// while its replacement is pending or has failed.
    pub fn page(
        &mut self,
        preview: Stateful<Div>,
        doc: Option<&Arc<Document>>,
        index: usize,
        cx: &mut Context<Viewer>,
    ) -> Stateful<Div> {
        let Some(doc) = doc.filter(|d| self.active && self.reading && index < d.pages.len()) else {
            self.page = None;
            return preview;
        };
        let key = Arc::downgrade(doc);
        if let Some(page) = &self.page
            && page.document.ptr_eq(&key)
            && page.index == index
        {
            return match &page.label {
                Some(label) => self.node(preview, label.clone(), None),
                None => preview,
            };
        }
        let document = doc.clone();
        let read = cx.background_spawn(async move { reading::page(&document, index) });
        let task = cx.spawn(async move |this, cx| {
            let label = read.await;
            let _ = this.update(cx, |view, cx| {
                if let Some(page) = &mut view.access.page
                    && page.document.ptr_eq(&key)
                    && page.index == index
                {
                    page.label = Some(label);
                    cx.notify();
                }
            });
        });
        self.page = Some(PageReading {
            document: Arc::downgrade(doc),
            index,
            label: None,
            _task: task,
        });
        preview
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
