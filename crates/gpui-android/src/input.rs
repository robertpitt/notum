//! Android sends a snapshot of all pointers. Never synthesize intermediate
//! geometry by advancing just one contact of a moving pair.
pub const MAX: usize = 32;
pub const DOWN: i32 = 0;
pub const UP: i32 = 1;
pub const MOVE: i32 = 2;
pub const CANCEL: i32 = 3;
pub const ADD: i32 = 5;
pub const REMOVE: i32 = 6;
pub const HOVER_MOVE: i32 = 7;
pub const SCROLL: i32 = 8;
pub const HOVER_ENTER: i32 = 9;
pub const HOVER_EXIT: i32 = 10;
// Android KeyEvent.META_*_ON, shared by Java and the NDK.
pub const SHIFT: i32 = 1;
pub const CTRL: i32 = 0x1000;
const FLAG_CANCELED: i32 = 0x20;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Contact {
    pub id: i32,
    pub x: f32,
    pub y: f32,
}

#[derive(Debug)]
pub struct Sample {
    pub time_ns: i64,
    pub device: i32,
    pub action: i32,
    pub index: usize,
    pub flags: i32,
    pub count: usize,
    pub contacts: [Contact; MAX],
    pub pointer: Pointer,
}

#[derive(Default, Debug, Copy, Clone)]
pub struct Pointer {
    pub pressure: Option<f32>,
    pub modifiers: i32,
    pub wheel: [f32; 2],
}

impl Sample {
    pub fn force(&self, phase: Phase, contact: Contact) -> Option<f32> {
        if phase == Phase::Cancel || self.contacts[0].id != contact.id {
            return None;
        }
        self.pointer
            .pressure
            .filter(|p| p.is_finite() && *p >= 0.)
            .map(|p| p.min(1.))
    }

    pub fn valid(&self) -> bool {
        if self.action == CANCEL {
            return true;
        }
        if self.index >= self.count || self.count > MAX || self.time_ns < 0 {
            return false;
        }
        match self.action {
            DOWN | UP | HOVER_ENTER | HOVER_MOVE | HOVER_EXIT if self.count == 1 => (),
            SCROLL if self.count == 1 && self.pointer.wheel.into_iter().all(f32::is_finite) => (),
            ADD | REMOVE if self.count > 1 => (),
            MOVE => (),
            _ => return false,
        }
        let mut seen = 0u32;
        for p in &self.contacts[..self.count] {
            if !(0..32).contains(&p.id)
                || !p.x.is_finite()
                || !p.y.is_finite()
                || seen & (1 << p.id) != 0
            {
                return false;
            }
            seen |= 1 << p.id;
        }
        true
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Phase {
    Start,
    Move,
    End,
    Cancel,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Gesture {
    Touch(u64, Phase, Contact),
    Pinch(Phase, f32, f32, f32),
    Hover(Contact, bool, i32),
    Wheel(Contact, [f32; 2], i32),
}

#[derive(Default, Clone, Copy)]
enum State {
    #[default]
    Idle,
    Single(Contact),
    Pair {
        ids: [i32; 2],
        center: (f32, f32),
        span: f32,
        started: bool,
    },
}

#[derive(Default)]
pub struct Recognizer {
    state: State,
    serial: u64,
    device: i32,
    time_ns: i64,
}

impl Recognizer {
    pub fn cancel(&mut self, mut send: impl FnMut(Gesture)) {
        match std::mem::take(&mut self.state) {
            State::Single(p) => send(Gesture::Touch(self.serial, Phase::Cancel, p)),
            State::Pair {
                center: (x, y),
                started: true,
                ..
            } => send(Gesture::Pinch(Phase::Cancel, x, y, 0.)),
            _ => (),
        }
    }

    pub fn process(
        &mut self,
        s: &Sample,
        eligible: impl Fn(Contact) -> bool,
        mut send: impl FnMut(Gesture),
    ) {
        if !s.valid() || s.action == CANCEL {
            self.cancel(send);
            return;
        }
        // Hover and wheel events have their own device and time sequence.
        // Interleaving them must never cancel or rebase an ongoing drag.
        if matches!(s.action, HOVER_ENTER | HOVER_MOVE | HOVER_EXIT | SCROLL) {
            if !matches!(self.state, State::Idle) {
                return;
            }
            let point = s.contacts[0];
            let keys = s.pointer.modifiers;
            let [dx, dy] = s.pointer.wheel;
            if s.action != SCROLL {
                send(Gesture::Hover(point, s.action == HOVER_EXIT, keys));
            } else if keys & CTRL != 0 && dy != 0. && eligible(point) {
                let delta = (dy.clamp(-5., 5.) * 0.2).exp2() - 1.;
                send(Gesture::Pinch(Phase::Start, point.x, point.y, 0.));
                send(Gesture::Pinch(Phase::Move, point.x, point.y, delta));
                send(Gesture::Pinch(Phase::End, point.x, point.y, 0.));
            } else if dx != 0. || dy != 0. {
                let lines = if keys & SHIFT != 0 && dx == 0. {
                    [dy, 0.]
                } else {
                    [-dx, dy]
                };
                send(Gesture::Wheel(point, lines, keys));
            }
            return;
        }
        if s.action == DOWN {
            self.cancel(&mut send);
            self.serial = self.serial.wrapping_add(1);
            self.time_ns = s.time_ns;
            self.device = s.device;
            self.state = State::Single(s.contacts[0]);
            send(Gesture::Touch(self.serial, Phase::Start, s.contacts[0]));
            return;
        }
        if s.device != self.device || s.time_ns < self.time_ns {
            self.cancel(send);
            return;
        }
        self.time_ns = s.time_ns;
        let contact = |id| s.contacts[..s.count].iter().copied().find(|p| p.id == id);
        let changed = s.contacts[s.index];
        let lifting = matches!(s.action, UP | REMOVE);
        let canceled = s.flags & FLAG_CANCELED != 0;
        match self.state {
            State::Idle => (),
            State::Single(last) => {
                let Some(p) = contact(last.id) else {
                    return self.cancel(send);
                };
                if lifting && changed.id == p.id {
                    let phase = if canceled { Phase::Cancel } else { Phase::End };
                    send(Gesture::Touch(self.serial, phase, p));
                    self.state = State::Idle;
                } else if s.action == ADD
                    && s.count == 2
                    && changed.id != p.id
                    && eligible(p)
                    && eligible(changed)
                {
                    self.cancel(&mut send);
                    let (center, span) = geometry(p, changed);
                    let started = span > f32::EPSILON;
                    self.state = State::Pair {
                        ids: [p.id, changed.id],
                        center,
                        span,
                        started,
                    };
                    if started {
                        send(Gesture::Pinch(Phase::Start, center.0, center.1, 0.));
                    }
                } else if s.action == MOVE {
                    self.state = State::Single(p);
                    send(Gesture::Touch(self.serial, Phase::Move, p));
                }
            }
            State::Pair {
                ids,
                center,
                span,
                started,
            } => {
                let (Some(a), Some(b)) = (contact(ids[0]), contact(ids[1])) else {
                    return self.cancel(send);
                };
                let ending = lifting && ids.contains(&changed.id);
                if ending && canceled {
                    return self.cancel(send);
                }
                let (next, distance) = geometry(a, b);
                let separated = distance > f32::EPSILON;
                if !started && separated && !ending {
                    send(Gesture::Pinch(Phase::Start, next.0, next.1, 0.));
                } else if started && separated && (center != next || distance != span) {
                    let delta = if span > f32::EPSILON {
                        distance / span - 1.
                    } else {
                        0.
                    };
                    send(Gesture::Pinch(Phase::Move, next.0, next.1, delta));
                }
                if ending {
                    if started {
                        send(Gesture::Pinch(Phase::End, next.0, next.1, 0.));
                    }
                    // Remaining fingers must lift before the next DOWN.
                    self.state = State::Idle;
                } else {
                    self.state = State::Pair {
                        ids,
                        center: next,
                        span: distance,
                        started: started || separated,
                    };
                }
            }
        }
    }
}

fn geometry(a: Contact, b: Contact) -> ((f32, f32), f32) {
    (
        ((a.x + b.x) * 0.5, (a.y + b.y) * 0.5),
        (a.x - b.x).hypot(a.y - b.y),
    )
}
